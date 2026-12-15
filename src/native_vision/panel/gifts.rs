//! Regions in a single gift row cannot borrow an item or a count from another.
use super::*;
use crate::actions::{GiftRow, Policy};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ScrollSpec {
    thumb: Mark,
    x: usize,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Page {
    pub rows: Vec<GiftRow>,
    pub to_y: Option<usize>,
}

use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RowSpec {
    band: [usize; 2],
    button: Mark,
    fields: BTreeMap<String, Field>,
}

impl Panel {
    pub(super) fn validate_rows<'a>(
        &'a self,
        marks: &mut Vec<&'a Mark>,
        [width, height]: [usize; 2],
    ) -> Result<()> {
        ensure!(
            !matches!(self.screen.as_str(), "scroll_gifts" | "gift_end"),
            "一覧移動は gift_list で登録してください"
        );
        if self.screen != "gift_list" {
            ensure!(
                self.scroll.is_none() && self.end_mark.is_none(),
                "受取スクロールは gift_list 専用です"
            );
            ensure!(self.gift_rows.is_empty(), "gift_rows は gift_list 専用です");
            return Ok(());
        }
        ensure!(
            !self.gift_rows.is_empty()
                && self.fields.len() == 1
                && self.fields.contains_key("free_slots"),
            "受取一覧の空き枠または行が未登録です"
        );
        if let Some(spec) = &self.scroll {
            ensure!(
                self.gift_rows.len() >= 2
                    && spec.x >= 8
                    && spec.x < width.saturating_sub(8)
                    && self.gift_rows.iter().all(|r| {
                        let [x, _, w, _] = r.button.rect;
                        spec.x + 8 < x || x.saturating_add(w).saturating_add(8) < spec.x
                    }),
                "受取ボタンから離れた移動位置と2行以上が必要です"
            );
            marks.push(&spec.thumb);
        }
        if let Some(end) = &self.end_mark {
            marks.push(end);
        }
        let mut end = 0;
        for row in &self.gift_rows {
            let [top, bottom] = row.band;
            ensure!(
                end <= top && top < bottom && bottom <= height,
                "受取行の範囲または順序が不正です"
            );
            end = bottom;
            let inside =
                |[_, y, _, h]: [usize; 4]| y >= top && h >= 8 && y.saturating_add(h) <= bottom;
            ensure!(
                inside(row.button.rect) && row.fields.len() == 3,
                "受取行のボタンまたは項目数不正"
            );
            marks.push(&row.button);
            for key in ["row", "item", "quantity"] {
                match row.fields.get(key) {
                    Some(Field::Choices(items)) if !items.is_empty() => {
                        for item in items {
                            ensure!(
                                inside(item.mark.rect)
                                    && item.mark.rect != row.button.rect
                                    && if key == "quantity" {
                                        item.value.is_u64()
                                    } else {
                                        item.value.as_str().is_some_and(|s| !s.trim().is_empty())
                                    },
                                "受取行の画像範囲または値が不正です"
                            );
                            marks.push(&item.mark);
                        }
                    }
                    Some(Field::Digits(rect))
                        if key == "quantity"
                            && inside(*rect)
                            && rect[2] > 0
                            && rect[0].saturating_add(rect[2]) <= width => {}
                    _ => anyhow::bail!("受取行の {key} を照合できません"),
                }
            }
        }
        Ok(())
    }
}
impl Reader<'_> {
    pub(crate) fn select_policy(&mut self, policy: &Policy) {
        self.remaining_gifts(policy, 0);
        self.material_budget(policy, &Default::default());
    }

    pub(crate) fn remaining_gifts(&mut self, policy: &Policy, received: u32) {
        self.gifts = match policy {
            Policy::Lottery {
                on_full: Some(plan),
                ..
            } => Some((
                plan.item.clone(),
                plan.max_stack.min(plan.max_total.saturating_sub(received)),
            )),
            Policy::Gifts {
                item,
                max_stack,
                max_total,
                ..
            } => Some((
                item.clone(),
                (*max_stack).min(max_total.saturating_sub(received)),
            )),
            _ => None,
        };
    }

    pub(super) fn choose_gift(
        &mut self,
        image: &Pixels,
        panel: &Panel,
        common: Value,
        page: &mut Page,
    ) -> Result<(Value, [usize; 4])> {
        let (wanted, limit) = self.gifts.clone().context("受取条件がありません")?;
        let capacity = common["free_slots"].as_u64().context("受取枠が不明です")?;
        let mut seen = BTreeSet::new();
        let mut choice = None;
        for row in &panel.gift_rows {
            ensure!(
                row.button.matches(self, image)?,
                "受取行の位置が変わりました"
            );
            let mut data = fields(self, image, &row.fields)?;
            let key = data["row"].as_str().context("受取行が不明です")?;
            ensure!(
                !key.trim().is_empty() && seen.insert(key.to_owned()),
                "受取行が重複しています"
            );
            let item = data["item"].as_str().context("受取品が不明です")?;
            let quantity = data["quantity"].as_u64().context("受取数が不明です")?;
            ensure!(quantity > 0, "受取数が0です");
            page.rows.push(serde_json::from_value(data.clone())?);
            if choice.is_none() && item == wanted && quantity <= u64::from(limit).min(capacity) {
                data["screen"] = "gift".into();
                data["free_slots"] = capacity.into();
                choice = Some((data, row.button.rect));
            }
        }
        if let Some(selected) = choice {
            return Ok(selected);
        }
        let end = panel
            .end_mark
            .as_ref()
            .map(|m| m.matches(self, image))
            .transpose()?
            .unwrap_or(false);
        let scroll = panel
            .scroll
            .as_ref()
            .map(|s| s.thumb.matches(self, image))
            .transpose()?
            .unwrap_or(false);
        ensure!(!(scroll && end), "一覧の末尾と移動位置が重複しています");
        if end {
            return Ok((
                serde_json::json!({"screen":"gift_end","free_slots":capacity}),
                panel.button.rect,
            ));
        }
        let spec = panel
            .scroll
            .as_ref()
            .filter(|_| scroll)
            .context("対象の受取行が見つかりません")?;
        let center = |row: &RowSpec| row.band[0] + (row.band[1] - row.band[0]) / 2;
        let top = panel.gift_rows.first().context("先頭行がありません")?;
        let last = panel.gift_rows.last().context("末尾行がありません")?;
        page.to_y = Some(center(top));
        Ok((
            serde_json::json!({"screen":"scroll_gifts","rows":page.rows,"free_slots":capacity}),
            [spec.x, center(last), 0, 0],
        ))
    }
}
