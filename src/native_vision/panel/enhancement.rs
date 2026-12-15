use super::{Field, Panel, Reader, Reading, expected_result, materials};
use crate::actions::{Screen, Target, enhancement::EnhancementResult};
use anyhow::{Context, Result, ensure};
use serde_json::Value;

impl Reader<'_> {
    pub(crate) fn has_ascension_return(&self) -> bool {
        self.profile
            .panels
            .iter()
            .any(|panel| panel.screen == "ascend_return")
    }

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
    pub(super) fn validate_ascension_return(&self) -> Result<()> {
        if self.screen != "ascend_return" {
            return Ok(());
        }
        ensure!(
            self.fields.len() == 5
                && ["target", "level", "level_cap", "stage", "qp"]
                    .iter()
                    .all(|name| self.fields.contains_key(*name)),
            "再臨から戻る画面には対象、現在Lv、新上限Lv、段階、QPが必要です"
        );
        let title = materials::rect(self.title.rect);
        let button = materials::rect(self.button.rect);
        ensure!(
            !materials::overlaps(title, button),
            "再臨から戻るボタンは見出しと別の画面範囲に登録してください",
        );
        let mut occupied = vec![title, button];
        for field in self.fields.values() {
            occupy(field, &mut occupied)?;
        }
        Ok(())
    }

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

    // A possible Great/Super success or a refund cannot serve as the only
    // receipt for a normal spend. Optional results are verified on arrival.
    pub(super) fn can_prove_normal(&self, before: &Screen, expected: &Value) -> bool {
        let Screen::Enhance {
            target: Target::Servant { .. } | Target::CraftEssence { .. },
            after,
            level_cap,
            ..
        } = before
        else {
            return false;
        };
        if self.screen != "enhance_result"
            || self.has_refund_evidence()
            || !self
                .fields
                .get("success")
                .is_some_and(|field| field.accepts(&Value::from("normal")))
            || !expected.as_object().unwrap().iter().all(|(key, value)| {
                key == "screen"
                    || self
                        .fields
                        .get(key)
                        .is_some_and(|field| field.accepts(value))
            })
            || ["base_slot", "base_rarity"]
                .iter()
                .any(|key| self.fields.contains_key(*key) != expected.get(key).is_some())
        {
            return false;
        }
        let remaining = self.fields.get("remaining_exp");
        if after == level_cap {
            remaining.is_none() || can_read_amount(remaining, 0, 0)
        } else {
            can_read_amount(remaining, 1, u32::MAX)
        }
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
    pub(crate) fn matches_ascension_return(&self, ascension: &Screen) -> bool {
        expected_result(ascension).is_some_and(|mut proof| {
            proof["screen"] = "ascend_return".into();
            self.fields == proof
        })
    }

    pub(crate) fn matches_level_after_ascension(&self, ascension: &Screen) -> bool {
        let Screen::Ascend {
            target,
            current,
            next_cap,
            qp,
            cost,
            ..
        } = ascension
        else {
            return false;
        };
        matches!(
            self.fields["screen"].as_str(),
            Some("enhance" | "enhance_ready")
        ) && matches!(self.checked(), Ok(Screen::Enhance {
                target: shown, current: level, level_cap: cap, qp: balance, ..
            }) if &shown == target && level == *current && cap == *next_cap
                && Some(balance) == qp.checked_sub(*cost))
    }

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
