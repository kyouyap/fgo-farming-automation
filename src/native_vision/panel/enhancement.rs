use super::{Field, Panel, Reader, Reading, materials};
use crate::actions::{Screen, Target, enhancement::EnhancementResult};
use anyhow::{Context, Result, ensure};
use serde_json::Value;

impl Reader<'_> {
    pub(crate) fn validate_result_advances(&self) -> Result<()> {
        ensure!(
            self.profile
                .panels
                .iter()
                .all(|panel| !panel.advance || !panel.has_refund_evidence()),
            "QP返還を照合する強化結果に advance: true は指定できません"
        );
        Ok(())
    }
}

impl Panel {
    pub(super) fn validate_enhancement_result(&self) -> Result<()> {
        if !self.has_enhancement_evidence() {
            return Ok(());
        }
        ensure!(
            self.fields.contains_key("target")
                && self.fields.contains_key("level")
                && self.fields.contains_key("qp")
                && self.fields.keys().all(|name| matches!(
                    name.as_str(),
                    "target"
                        | "level"
                        | "qp"
                        | "remaining_exp"
                        | "base_slot"
                        | "base_rarity"
                        | "success"
                        | "refund"
                )),
            "強化結果の証拠項目が不正です"
        );
        if let Some(success) = self.fields.get("success") {
            ensure!(
                matches!(success, Field::Choices(choices) if choices.iter().all(|choice| {
                    matches!(choice.value.as_str(), Some("normal" | "great" | "super"))
                })),
                "強化の成功表示には normal、great、super のいずれかが必要です"
            );
        }
        if let Some(refund) = self.fields.get("refund") {
            ensure!(
                matches!(refund, Field::Group(group) if group.len() == 2
                    && matches!(group.get("shown"), Some(Field::Choices(choices)) if choices.iter().all(|choice| choice.value == true))
                    && group.contains_key("qp")),
                "返還表示と返還QPを別々に登録してください"
            );
        }

        let mut occupied = vec![
            materials::rect(self.title.rect),
            materials::rect(self.button.rect),
        ];
        for field in self.fields.values() {
            occupy(field, &mut occupied)?;
        }
        Ok(())
    }

    pub(super) fn has_refund_evidence(&self) -> bool {
        self.screen == "enhance_result" && self.fields.contains_key("refund")
    }

    pub(super) fn has_enhancement_evidence(&self) -> bool {
        self.screen == "enhance_result"
            && (self.fields.contains_key("success") || self.fields.contains_key("refund"))
    }

    pub(super) fn can_prove_enhancement(&self, before: &Screen, expected: &Value) -> bool {
        let Screen::Enhance {
            target: Target::Servant { .. } | Target::CraftEssence { .. },
            current,
            after,
            level_cap,
            qp,
            cost,
            exp,
            ..
        } = before
        else {
            return false;
        };
        if !self.has_enhancement_evidence()
            || !["target", "base_slot", "base_rarity"].iter().all(|key| {
                match (expected.get(key), self.fields.get(*key)) {
                    (Some(value), Some(field)) => field.accepts(value),
                    (None, None) => true,
                    _ => false,
                }
            })
        {
            return false;
        }

        let Some(balance) = qp.checked_sub(*cost) else {
            return false;
        };
        let final_qp = self.fields.get("qp");
        let supported_qp = match self.fields.get("refund") {
            Some(Field::Group(refund)) => match refund.get("qp") {
                Some(Field::Choices(choices)) => choices.iter().any(|choice| {
                    choice
                        .value
                        .as_u64()
                        .and_then(|value| u32::try_from(value).ok())
                        .filter(|amount| amount <= cost)
                        .is_some_and(|amount| {
                            can_read_amount(final_qp, balance + amount, balance + amount)
                        })
                }),
                Some(Field::Digits(_)) => can_read_amount(final_qp, balance, *qp),
                _ => false,
            },
            _ => can_read_amount(final_qp, balance, balance),
        };
        let success = self.fields.get("success");
        let normal = success.is_none_or(|field| field.accepts(&Value::from("normal")));
        let bonus = success.is_some_and(|field| {
            field.accepts(&Value::from("great")) || field.accepts(&Value::from("super"))
        });
        let highest = if bonus { *level_cap } else { *after };
        let level = self.fields.get("level");
        let remaining_exp = self.fields.get("remaining_exp");
        let same_level = after == current
            && current < level_cap
            && can_read_amount(level, *current, *current)
            && exp
                .as_ref()
                .and_then(|value| value.remaining.checked_sub(value.gain))
                .filter(|&amount| amount > 0)
                .is_some_and(|expected| {
                    (normal && can_read_amount(remaining_exp, expected, expected))
                        || (bonus && can_read_amount(remaining_exp, 1, expected - 1))
                });
        let below_cap = can_read_amount(
            level,
            (*after).max(current.saturating_add(1)),
            highest.min(level_cap.saturating_sub(1)),
        ) && can_read_amount(remaining_exp, 1, u32::MAX);
        let at_cap = highest == *level_cap
            && can_read_amount(level, *level_cap, *level_cap)
            && (remaining_exp.is_none() || can_read_amount(remaining_exp, 0, 0));
        supported_qp && (same_level || below_cap || at_cap)
    }
}

fn can_read_amount(field: Option<&Field>, min: u32, max: u32) -> bool {
    let range = u64::from(min)..=u64::from(max);
    match field {
        Some(Field::Digits(_)) => min <= max,
        Some(Field::Choices(choices)) => choices.iter().any(|choice| {
            choice
                .value
                .as_u64()
                .is_some_and(|amount| range.contains(&amount))
        }),
        _ => false,
    }
}

fn occupy(field: &Field, occupied: &mut Vec<super::Rect>) -> Result<()> {
    if let Field::Group(group) = field {
        for child in group.values() {
            occupy(child, occupied)?;
        }
    } else {
        occupied.extend(materials::independent_count(
            field,
            occupied,
            "強化結果の各項目は別々の画面範囲に登録してください",
        )?);
    }
    Ok(())
}

impl Reading {
    pub(super) fn has_enhancement_evidence(&self) -> bool {
        self.fields["screen"] == "enhance_result"
            && (self.fields.get("success").is_some() || self.fields.get("refund").is_some())
    }

    pub(crate) fn enhancement_result(&self, before: &Screen) -> Result<Option<EnhancementResult>> {
        if !self.has_enhancement_evidence() {
            return Ok(None);
        }
        ensure!(
            ["success", "refund", "remaining_exp"]
                .iter()
                .all(|key| self.fields.get(key).is_none_or(|value| !value.is_null())),
            "強化結果の登録済み項目を読めません"
        );
        let mut fields = self
            .fields
            .as_object()
            .context("強化結果が不明です")?
            .clone();
        fields.remove("screen");
        let result: EnhancementResult = serde_json::from_value(Value::Object(fields))?;
        result.verify(before)?;
        Ok(Some(result))
    }
}
