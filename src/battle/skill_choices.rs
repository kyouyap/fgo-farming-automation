use crate::{
    Decision::{self, Act, Stop, Wait},
    Intent,
    config::{ChoiceSkill, Quest, SkillChoice},
    mirror::Geometry,
    vision::{CaptureOrigins, Observation},
};

pub(super) struct Cast {
    key: u8,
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
            key: skill.key(),
            choices: skill.choices.clone(),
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
                if o.wave == Some(self.wave)
                    && o.turn == Some(self.turn)
                    && o.master_open == Some(false) =>
            {
                if !o.spent.contains(&self.key) || o.ready.contains(&self.key) {
                    return Some(Wait);
                }
                if self.picked == self.choices.len() {
                    None
                } else {
                    Some(Stop("選択肢の確認前にスキルが終了"))
                }
            }
            "skill_choice" => Some(self.pick(q, o)),
            _ => Some(Stop("選択式スキルの画面を照合できません")),
        }
    }

    fn pick(&mut self, q: &Quest, o: &Observation) -> Decision {
        let Some(proof) = o.skill_choice.as_ref() else {
            return Stop("選択式スキルの照合がありません");
        };
        if self.picked > 0 && self.choices[self.picked - 1].dialog == proof.dialog {
            return Wait;
        }
        let Some(choice) = self.choices.get(self.picked) else {
            return Stop("選択式スキルに予定外の選択肢が表示されました");
        };
        if proof.button(&choice.dialog, choice.option).is_none()
            || q.skill_choice_dialogs
                .get(&choice.dialog)
                .is_none_or(|dialog| proof.options.len() != dialog.options.len())
        {
            return Stop("選択式スキルの画面または選択肢が不一致");
        }
        self.picked += 1;
        Act(Intent::SkillChoicePick(
            choice.dialog.clone(),
            choice.option,
        ))
    }
}
