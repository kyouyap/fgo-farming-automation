use crate::{
    Decision::{self, Act, Stop, Wait},
    Intent,
    config::{ChoiceSkill, Quest, SkillChoice, SkillChoiceDialog},
    mirror::Geometry,
    vision::{CaptureOrigins, Observation},
};

pub(super) struct Cast {
    key: Option<u8>,
    choices: Vec<SkillChoice>,
    picked: usize,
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
            picked: 0,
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
        Self::picker(
            SkillChoice::Target {
                dialog: "single-target".into(),
                target: slot,
            },
            o,
            wave,
            turn,
        )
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
            picked: 0,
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
            _ => Some(Stop("選択式スキルの画面を照合できません")),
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
            _ => return Stop("選択式スキルの画面・対象枠・選択肢が不一致"),
        };
        self.picked += 1;
        Act(intent)
    }
}
