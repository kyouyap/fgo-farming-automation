//! Non-consuming navigation from the skill menu. Each requested skill has
//! its own registered level and button inside the same non-overlapping band.
use super::materials::{contains, overlaps, rect, scalar_rects};
use super::*;
use crate::actions::{Policy, Screen};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SkillRow {
    slot: u8,
    area: [usize; 4],
    button: Mark,
    level: Field,
}

impl Panel {
    pub(super) fn validate_skill_menu<'a>(
        &'a self,
        marks: &mut Vec<&'a Mark>,
        size: [usize; 2],
    ) -> Result<()> {
        ensure!(
            self.screen != "open_skill",
            "スキル一覧には skill_menu を指定してください"
        );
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
                        matches!(value.value.as_u64(), Some(1..=10)),
                        "スキルレベルが範囲外です"
                    );
                    marks.push(&value.mark);
                }
            }
            marks.push(&row.button);
        }
        Ok(())
    }
}

impl Reader<'_> {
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
                ..
            },
            _,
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
        let mut next = None;
        for row in &panel.skill_rows {
            let goal = skill_goals.get(&row.slot).context("指定外のスキル枠です")?;
            let value = read_field(self, image, &row.level, "level")?;
            let Some(level @ 1..=10) = value.as_u64() else {
                anyhow::bail!("スキル枠 {} のレベルが不明です", row.slot)
            };
            levels[usize::from(row.slot - 1)] = Some(level as u32);
            if level < u64::from(*goal) && next.is_none() {
                ensure!(row.button.matches(self, image)?, "スキルを選択できません");
                next = Some((row.slot, row.button.rect));
            }
        }
        let (slot, button) = next.context("指定した全スキルが目標に到達しています")?;
        let screen = Screen::OpenSkill {
            servant,
            slot,
            levels,
        };
        Ok((serde_json::to_value(screen)?, button))
    }
}
