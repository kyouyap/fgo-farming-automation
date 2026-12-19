use crate::{
    Decision::{self, Act, Stop, Wait},
    Intent,
    config::{
        AllySide, ChoiceSkill, Quest, SOLO_ALLY_DIALOG, SkillChoice, SkillChoiceDialog,
        TWO_ALLY_DIALOG,
    },
    mirror::Geometry,
    vision::{CaptureOrigins, Observation},
};

pub(super) struct Cast {
    key: Option<u8>,
    choices: Vec<SkillChoice>,
    compact_target: Option<SkillChoice>,
    picked: usize,
    settle_reads_left: u8,
    wave: u8,
    turn: u32,
    geometry: Geometry,
    origins: CaptureOrigins,
}

impl Cast {
    pub(super) fn begin(skill: &ChoiceSkill, o: &Observation, wave: u8, turn: u32) -> Option<Self> {
        if o.geometry.window == 0 || o.master_open != Some(false) || o.screen_overlap {
            return None;
        }
        Some(Self {
            key: Some(skill.key()),
            choices: skill.choices.clone(),
            compact_target: None,
            picked: 0,
            settle_reads_left: 0,
            wave,
            turn,
            geometry: o.geometry.clone(),
            origins: o.capture_origins.clone()?,
        })
    }

    pub(super) fn single(
        slot: u8,
        q: &Quest,
        o: &Observation,
        wave: u8,
        turn: u32,
    ) -> Option<Self> {
        if o.geometry.window == 0
            || o.screen_overlap
            || !matches!(q.skill_choice_dialogs.get("single-target"),
                Some(SkillChoiceDialog::Targets{targets,..}) if targets.contains_key(&slot))
        {
            return None;
        }
        let mut cast = Self::picker(
            SkillChoice::Target {
                dialog: "single-target".into(),
                target: slot,
            },
            o,
            wave,
            turn,
        )?;
        cast.settle_reads_left = 2;
        cast.compact_target = compact_target(o, slot)
            .filter(|choice| q.skill_choice_dialogs.contains_key(choice.dialog()));
        Some(cast)
    }
    pub(super) fn picker(
        choice: SkillChoice,
        o: &Observation,
        wave: u8,
        turn: u32,
    ) -> Option<Self> {
        if o.geometry.window == 0 || o.screen_overlap {
            return None;
        }
        Some(Self {
            key: None,
            choices: vec![choice],
            compact_target: None,
            picked: 0,
            settle_reads_left: 0,
            wave,
            turn,
            geometry: o.geometry.clone(),
            origins: o.capture_origins.clone()?,
        })
    }

    /// A complete cast advances the action cursor. Every other state yields a
    /// decision while leaving the same skill pending.
    pub(super) fn advance(&mut self, q: &Quest, o: &Observation) -> Option<Decision> {
        if o.geometry != self.geometry
            || o.capture_origins.as_ref() != Some(&self.origins)
            || o.screen_overlap
            || o.wave.is_some_and(|wave| wave != self.wave)
            || o.turn.is_some_and(|turn| turn != self.turn)
        {
            return Some(Stop("選択式スキルの画面・ターンが変化"));
        }
        match o.screen.as_str() {
            "unknown" | "loading" | "skill_animation" => Some(Wait),
            "battle"
                if self.key.is_none() && o.wave == Some(self.wave) && o.turn == Some(self.turn) =>
            {
                if self.picked == 1 {
                    None
                } else {
                    Some(Wait)
                }
            }
            "battle"
                if o.wave == Some(self.wave)
                    && o.turn == Some(self.turn)
                    && o.master_open == Some(false) =>
            {
                let Some(key) = self.key else {
                    return Some(Stop("味方対象の照合失敗"));
                };
                if !o.spent.contains(&key) || o.ready.contains(&key) {
                    return Some(Wait);
                }
                if self.picked == self.choices.len() {
                    None
                } else {
                    Some(Stop("選択肢の確認前にスキルが終了"))
                }
            }
            "skill_choice" | "target" => Some(self.pick(q, o)),
            "skill_choice_uncertain"
                if self.picked == 0
                    && self.settle_reads_left > 0
                    && o.skill_choice.is_none()
                    && o.skill_target.is_none() =>
            {
                // A newly opened standard recipient picker can still be drawing.
                // Do not consume, replay or advance either action on this read.
                self.settle_reads_left -= 1;
                Some(Wait)
            }
            _ => {
                eprintln!(
                    "[SKILL_PICKER_UNVERIFIED] screen={} expected_wave={} observed_wave={:?} expected_turn={} observed_turn={:?} target_proof={} option_proof={} picked={} settle_reads_left={}",
                    o.screen,
                    self.wave,
                    o.wave,
                    self.turn,
                    o.turn,
                    o.skill_target.is_some(),
                    o.skill_choice.is_some(),
                    self.picked,
                    self.settle_reads_left,
                );
                Some(Stop("選択式スキルの画面を照合できません"))
            }
        }
    }

    fn pick(&mut self, q: &Quest, o: &Observation) -> Decision {
        let id = match (&o.skill_choice, &o.skill_target) {
            (Some(choice), None) if o.screen == "skill_choice" => &choice.dialog,
            (None, Some(target)) => &target.dialog,
            _ => return Stop("選択式スキルの対象枠または選択肢を照合できません"),
        };
        if self.picked > 0 && self.choices[self.picked - 1].dialog() == id {
            return Wait;
        }
        if self.picked == 0
            && let Some(choice) = self.compact_target.take()
            && choice.dialog() == id
        {
            self.choices[0] = choice;
        }
        let Some(step) = self.choices.get(self.picked) else {
            return Stop("選択式スキルに予定外の選択肢が表示されました");
        };
        let intent = match (step, q.skill_choice_dialogs.get(id)) {
            (
                SkillChoice::Option { dialog, option, .. },
                Some(SkillChoiceDialog::Options { options, .. }),
            ) if o.skill_choice.as_ref().is_some_and(|proof| {
                proof.options.len() == options.len() && proof.button(dialog, *option).is_some()
            }) =>
            {
                Intent::SkillChoicePick(dialog.clone(), *option)
            }
            (
                SkillChoice::Target { dialog, target },
                Some(SkillChoiceDialog::Targets { targets, .. }),
            ) if o.skill_target.as_ref().is_some_and(|proof| {
                proof.targets.keys().eq(targets.keys()) && proof.button(dialog, *target).is_some()
            }) =>
            {
                Intent::SkillChoiceTarget(dialog.clone(), *target)
            }
            (SkillChoice::Side { dialog, side }, Some(SkillChoiceDialog::TwoTargets { .. }))
                if o.skill_target.as_ref().is_some_and(|proof| {
                    proof.targets.keys().copied().eq([1, 2])
                        && proof.button(dialog, side.button()).is_some()
                }) =>
            {
                Intent::SkillChoiceTarget(dialog.clone(), side.button())
            }
            _ => return Stop("選択式スキルの画面・対象枠・選択肢が不一致"),
        };
        self.picked += 1;
        Act(intent)
    }
}

fn compact_target(o: &Observation, slot: u8) -> Option<SkillChoice> {
    // Missing skill icons or names do not establish that a slot is empty.
    // The registered one- or two-person layout must independently confirm the count.
    let occupied: Vec<_> = (1..=3)
        .filter(|&front| {
            let name = &o.front_actors[usize::from(front - 1)];
            name.as_ref().is_some_and(|id| {
                o.front_actors
                    .iter()
                    .filter(|other| other.as_ref() == Some(id))
                    .count()
                    == 1
            }) || [&o.ready, &o.spent, &o.spam_ready, &o.spam_spent]
                .into_iter()
                .flatten()
                .any(|&key| ((front - 1) * 3 + 1..=front * 3).contains(&key))
        })
        .collect();
    let side = match occupied.as_slice() {
        [only] if *only == slot => {
            return Some(SkillChoice::Target {
                dialog: SOLO_ALLY_DIALOG.into(),
                target: 2,
            });
        }
        [left, _] if *left == slot => AllySide::Left,
        [_, right] if *right == slot => AllySide::Right,
        _ => return None,
    };
    Some(SkillChoice::Side {
        dialog: TWO_ALLY_DIALOG.into(),
        side,
    })
}
