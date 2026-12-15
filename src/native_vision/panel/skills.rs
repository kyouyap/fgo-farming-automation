//! Non-consuming navigation from the skill menu. Each requested skill has
//! its own registered level and button inside the same non-overlapping band.
use super::materials::{contains, overlaps, rect, scalar_rects};
use super::*;
use crate::actions::{Policy, Screen};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SkillRow {
    slot: u8,
    area: [usize; 4],
    pub(super) button: Mark,
    pub(super) level: Field,
}

impl Panel {
    pub(super) fn validate_skill_menu<'a>(
        &'a self,
        marks: &mut Vec<&'a Mark>,
        size: [usize; 2],
    ) -> Result<()> {
        ensure!(
            !matches!(self.screen.as_str(), "open_skill" | "skill_menu_arrived"),
            "スキル一覧には skill_menu を指定してください"
        );
        if self.screen == "skip_skill_shortage" {
            self.validate_skill_shortage()?;
        }
        if self.screen != "skill_menu" {
            ensure!(
                self.skill_rows.is_empty(),
                "skill_rows はスキル一覧専用です"
            );
            return Ok(());
        }
        let Some(Field::Choices(ids)) = self.fields.get("servant") else {
            anyhow::bail!("スキル一覧のサーヴァントが未登録です")
        };
        ensure!(
            self.fields.len() == 1 && !ids.is_empty() && (1..=3).contains(&self.skill_rows.len()),
            "スキル一覧の対象と行数が不正です"
        );
        let frame = Rect(0, 0, size[0], size[1]);
        let mut occupied = vec![rect(self.title.rect), rect(self.button.rect)];
        for id in ids {
            let area = rect(id.mark.rect);
            ensure!(
                id.value.as_str().is_some_and(|v| !v.trim().is_empty())
                    && !occupied.iter().any(|&o| overlaps(o, area)),
                "対象の顔と一覧の見出し・基準位置が重なっています"
            );
        }
        occupied.extend(ids.iter().map(|v| rect(v.mark.rect)));
        let mut last = 0;
        for row in &self.skill_rows {
            let area = rect(row.area);
            let button = rect(row.button.rect);
            ensure!(
                row.slot > last
                    && row.slot <= 3
                    && contains(frame, area)
                    && !occupied.iter().any(|&o| overlaps(o, area))
                    && contains(area, button),
                "スキル枠の順番、位置またはボタンが不正です"
            );
            last = row.slot;
            occupied.push(area);
            let levels = scalar_rects(&row.level)?;
            ensure!(
                !levels.is_empty()
                    && levels
                        .iter()
                        .all(|&r| r.2 > 0 && r.3 > 0 && contains(area, r) && !overlaps(button, r)),
                "スキルレベルと選択ボタンを同じ枠内の別の位置に登録してください"
            );
            if let Field::Choices(values) = &row.level {
                for value in values {
                    ensure!(
                        matches!(value.value.as_u64(), Some(1..=10)) || value.value == "locked",
                        "スキルレベルが範囲外です"
                    );
                    marks.push(&value.mark);
                }
            }
            marks.push(&row.button);
        }
        Ok(())
    }

    fn validate_skill_shortage(&self) -> Result<()> {
        let Some(Field::Group(shortage)) = self.fields.get("shortage") else {
            anyhow::bail!("素材不足の読み取り範囲が未登録です");
        };
        ensure!(
            self.fields.len() == 4 && shortage.len() == 3,
            "素材不足画面の項目が不正です"
        );
        let mut occupied = vec![rect(self.title.rect), rect(self.button.rect)];
        ensure!(
            !overlaps(occupied[0], occupied[1]),
            "素材不足の見出しと閉じるボタンが重なっています"
        );
        for (fields, key) in [
            (&self.fields, "servant"),
            (&self.fields, "slot"),
            (&self.fields, "current"),
            (shortage, "material"),
            (shortage, "required"),
            (shortage, "stock"),
        ] {
            let field = fields
                .get(key)
                .with_context(|| format!("素材不足画面の {key} が未登録です"))?;
            if matches!(key, "servant" | "material") {
                ensure!(
                    matches!(field, Field::Choices(values) if !values.is_empty()
                        && values.iter().all(|v| v.value.as_str().is_some_and(|s| !s.trim().is_empty()))),
                    "素材とサーヴァントは識別画像で登録してください"
                );
            }
            let regions = scalar_rects(field)?;
            ensure!(
                !regions.is_empty()
                    && !regions
                        .iter()
                        .any(|&area| occupied.iter().any(|&other| overlaps(area, other))),
                "素材不足の見出し・対象・枠・レベル・素材・数量・ボタンは別々の領域に登録してください"
            );
            occupied.extend(regions);
        }
        Ok(())
    }
}

impl Reader<'_> {
    fn skill_menus<'r>(
        &'r self,
        servant: &'r str,
        goals: &'r BTreeMap<u8, u32>,
    ) -> impl Iterator<Item = &'r Panel> + 'r {
        self.profile.panels.iter().filter(move |panel| {
            panel.screen == "skill_menu"
                && panel
                    .fields
                    .get("servant")
                    .is_some_and(|f| f.accepts(&Value::from(servant)))
                && panel
                    .skill_rows
                    .iter()
                    .map(|row| row.slot)
                    .eq(goals.keys().copied())
        })
    }

    pub(super) fn has_skill_menu(&self, servant: &str, goals: &BTreeMap<u8, u32>) -> bool {
        self.skill_menus(servant, goals).next().is_some()
    }

    pub(super) fn registers_locked_only(
        &self,
        servant: &str,
        goals: &BTreeMap<u8, u32>,
        slot: u8,
    ) -> bool {
        self.has_skill_menu(servant, goals)
            && self.skill_menus(servant, goals).all(|panel| {
                panel
                    .skill_rows
                    .iter()
                    .find(|row| row.slot == slot)
                    .is_some_and(|row| {
                        matches!(&row.level, Field::Choices(values) if !values.is_empty()
                        && values.iter().all(|choice| choice.value == "locked"))
                    })
            })
    }

    pub(super) fn can_verify_shortage_dismissal(
        &self,
        servant: &str,
        slot: u8,
        current: u32,
    ) -> bool {
        self.profile.panels.iter().any(|panel| {
            panel.screen == "skill_menu"
                && panel
                    .fields
                    .get("servant")
                    .is_some_and(|f| f.accepts(&Value::from(servant)))
                && panel
                    .skill_rows
                    .iter()
                    .any(|row| row.slot == slot && row.level.accepts(&Value::from(current)))
        })
    }

    pub(super) fn choose_skill(
        &mut self,
        image: &Pixels,
        panel: &Panel,
        common: Value,
    ) -> Result<(Value, [usize; 4])> {
        let Some((
            Policy::SkillUpgrade {
                servant,
                skill_goals,
                skip_material_shortages,
                skip_locked_skills,
                ..
            },
            usage,
        )) = self.material_plan.clone()
        else {
            anyhow::bail!("スキル強化の設定を確認できません")
        };
        ensure!(
            common["servant"].as_str() == Some(servant.as_str())
                && panel.skill_rows.len() == skill_goals.len(),
            "サーヴァントまたはスキル枠が一致しません"
        );
        let mut levels = [None; 3];
        let mut locked_skills = BTreeSet::new();
        let mut next = None;
        for row in &panel.skill_rows {
            let goal = skill_goals.get(&row.slot).context("指定外のスキル枠です")?;
            let value = read_field(self, image, &row.level, "level")?;
            if value == "locked" {
                ensure!(
                    skip_locked_skills
                        && !usage.skill_levels.contains_key(&row.slot)
                        && !usage.skill_shortages.contains_key(&row.slot),
                    "スキル枠 {} の未解放表示を確認しました",
                    row.slot
                );
                locked_skills.insert(row.slot);
                continue;
            }
            ensure!(
                !usage.locked_skills.contains(&row.slot),
                "スキル枠 {} の未解放の記録が現在の表示と一致しません",
                row.slot
            );
            let Some(level @ 1..=10) = value.as_u64() else {
                anyhow::bail!("スキル枠 {} のレベルが不明です", row.slot)
            };
            levels[usize::from(row.slot - 1)] = Some(level as u32);
            if level < u64::from(*goal)
                && !usage.skill_shortages.contains_key(&row.slot)
                && next.is_none()
            {
                next = Some(row);
            }
        }
        if let Some(row) = next {
            if row.button.matches(self, image)? {
                let screen = Screen::OpenSkill {
                    servant,
                    slot: row.slot,
                    levels,
                    locked_skills,
                };
                return Ok((serde_json::to_value(screen)?, row.button.rect));
            }
            ensure!(skip_material_shortages, "スキルを選択できません");
        } else {
            ensure!(
                skip_material_shortages || !locked_skills.is_empty(),
                "指定した全スキルが目標に到達しています"
            );
        }
        // A positively read menu may settle the dismissal even when it has no
        // next selectable row. This reading cannot authorize an input.
        let screen = Screen::SkillMenuArrived {
            servant,
            levels,
            locked_skills,
        };
        Ok((serde_json::to_value(screen)?, panel.button.rect))
    }
}
