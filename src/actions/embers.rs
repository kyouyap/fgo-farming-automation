use super::{Policy, Screen, Target, Usage};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    max_embers: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    allow_minimum: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    AutoFill,
    CheckLowQp,
    Minimum,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    target: Target,
    current: u32,
    level_cap: u32,
    qp: u32,
    mode: Mode,
    #[serde(skip_serializing_if = "Option::is_none")]
    required_qp: Option<u32>,
}

impl Choice {
    pub(crate) fn belongs_to(&self, target: &Target) -> bool {
        &self.target == target
    }

    pub(crate) fn matches(&self, arrival: &Screen) -> bool {
        if let Screen::ChooseEmbers { choice } = arrival {
            let transition = match (self.mode, choice.mode) {
                (Mode::AutoFill, Mode::CheckLowQp | Mode::Minimum) => true,
                (Mode::CheckLowQp, Mode::Minimum) => self.required_qp == choice.required_qp,
                _ => false,
            };
            return transition
                && choice
                    .required_qp
                    .is_some_and(|required| required > self.qp)
                && self.target == choice.target
                && self.current == choice.current
                && self.level_cap == choice.level_cap
                && self.qp == choice.qp;
        }
        self.mode != Mode::CheckLowQp
            && matches!(arrival, Screen::Enhance {
            target, current, level_cap, qp, cost, ce_bomb: None, selected_total, ..
        } if *target == self.target && *current == self.current && *level_cap == self.level_cap
            && *qp == self.qp && *cost > 0 && *cost <= *qp && *selected_total > 0
            && (self.mode != Mode::Minimum || *selected_total == 1))
    }

    pub(crate) fn low_qp_destination(&self) -> Option<serde_json::Value> {
        (self.mode == Mode::CheckLowQp).then(|| {
            serde_json::to_value(Self {
                mode: Mode::Minimum,
                ..self.clone()
            })
            .expect("serializable choice")
        })
    }

    pub(crate) fn identity(&self) -> serde_json::Value {
        serde_json::json!({"target": self.target, "current": self.current, "level_cap": self.level_cap, "qp": self.qp})
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stage", rename_all = "snake_case", deny_unknown_fields)]
pub enum Stage {
    AwaitingSelection { choice: Choice },
    LowQpCheck { choice: Choice },
    LowQp { choice: Choice },
    Selected { confirmation: Box<Screen> },
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResultProof {
    pub(crate) ember_arrival: Box<Screen>,
}

impl ResultProof {
    pub(crate) fn apply(&self, before: &Screen, usage: &mut Usage) -> Result<()> {
        let Screen::ChooseEmbers { choice } = before else {
            anyhow::bail!("種火選択に対応する予約がありません");
        };
        ensure!(
            matches!(&usage.ember_stage, Some(Stage::AwaitingSelection { choice: pending }) if pending == choice)
                && choice.matches(&self.ember_arrival),
            "選ばれた種火・対象・QPを照合できません"
        );
        usage.ember_stage = Some(match self.ember_arrival.as_ref() {
            Screen::ChooseEmbers { choice } => match choice.mode {
                Mode::CheckLowQp => Stage::LowQpCheck {
                    choice: choice.clone(),
                },
                _ => Stage::LowQp {
                    choice: choice.clone(),
                },
            },
            _ => Stage::Selected {
                confirmation: self.ember_arrival.clone(),
            },
        });
        Ok(())
    }
}

impl Policy {
    pub(crate) fn uses_ember_selection(&self) -> bool {
        matches!(
            self,
            Self::Enhance {
                ember_selection: Some(_),
                ..
            }
        )
    }

    pub(super) fn validate_ember_plan(&self) -> Result<()> {
        if let Self::Enhance {
            target,
            ember_selection: Some(plan),
            ce_bomb,
            pick_materials,
            ..
        } = self
        {
            ensure!(
                matches!(target, Target::Servant { id } if !id.trim().is_empty())
                    && ce_bomb.is_none()
                    && !pick_materials
                    && (1..=20).contains(&plan.max_embers),
                "種火の自動選択にはサーヴァント強化と1〜20個の上限が必要です"
            );
        }
        Ok(())
    }

    pub(super) fn review_embers(&self, choice: &Choice, state: &mut Usage) -> Result<()> {
        let Self::Enhance {
            target,
            goal,
            max_qp,
            ember_selection: Some(plan),
            ..
        } = self
        else {
            anyhow::bail!("種火の自動選択が許可されていません");
        };
        ensure!(
            &choice.target == target
                && choice.current > 0
                && choice.current < *goal
                && choice.current < choice.level_cap
                && choice.qp > 0
                && state.spent < *max_qp
                && state.redirected.is_none()
                && state.level.is_none_or(|level| level == choice.current)
                && state.cap.is_none_or(|cap| cap == choice.level_cap),
            "種火選択の対象・レベル・予算が一致しません"
        );
        ensure!(
            match choice.mode {
                Mode::AutoFill => choice.required_qp.is_none() && state.ember_stage.is_none(),
                Mode::CheckLowQp =>
                    plan.allow_minimum
                        && choice.required_qp.is_some_and(|qp| qp > choice.qp)
                        && matches!(&state.ember_stage, Some(Stage::LowQpCheck { choice: pending }) if pending == choice),
                Mode::Minimum =>
                    plan.allow_minimum
                        && choice.required_qp.is_some_and(|qp| qp > choice.qp)
                        && matches!(&state.ember_stage, Some(Stage::LowQp { choice: pending }) if pending == choice),
            },
            "最小数の種火を選ぶには確定済みのQP不足の表示と許可が必要です"
        );
        state.ember_stage = Some(Stage::AwaitingSelection {
            choice: choice.clone(),
        });
        Ok(())
    }

    pub(crate) fn validate_ember_arrival(
        &self,
        reserved: &Usage,
        before: &Screen,
        arrival: Screen,
    ) -> Result<()> {
        let mut usage = reserved.clone();
        let proof = ResultProof {
            ember_arrival: Box::new(arrival),
        };
        proof.apply(before, &mut usage)?;
        if matches!(proof.ember_arrival.as_ref(), Screen::Enhance { .. }) {
            self.review(&proof.ember_arrival, &mut usage)?;
        }
        Ok(())
    }

    pub(super) fn require_ember_confirmation(&self, screen: &Screen, state: &Usage) -> Result<()> {
        if matches!(screen, Screen::ChooseEmbers { .. }) {
            return Ok(()); // The choice is verified separately before reserving its move.
        }
        if state.ember_stage.is_some()
            || (self.uses_ember_selection() && matches!(screen, Screen::Enhance { .. }))
        {
            let Self::Enhance {
                ember_selection: Some(plan),
                ..
            } = self
            else {
                anyhow::bail!("種火の自動選択が許可されていません");
            };
            ensure!(
                matches!(screen, Screen::Enhance { selected_total, .. } if *selected_total <= plan.max_embers)
                    && matches!(&state.ember_stage, Some(Stage::Selected { confirmation }) if confirmation.as_ref() == screen),
                "強化画面が確定済みの種火・QP・レベルと一致しません"
            );
        }
        Ok(())
    }
}
