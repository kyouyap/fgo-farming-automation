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
    checked_button: Option<Mark>,
    fields: BTreeMap<String, Field>,
}

impl Panel {
    pub(super) fn validate_rows<'a>(
        &'a self,
        marks: &mut Vec<&'a Mark>,
        [width, height]: [usize; 2],
        select_gifts: bool,
    ) -> Result<()> {
        ensure!(
            !matches!(
                self.screen.as_str(),
                "scroll_gifts" | "gift_end" | "select_gift" | "receive_gift"
            ),
            "一覧移動は gift_list で登録してください"
        );
        if self.screen != "gift_list" {
            ensure!(
                self.scroll.is_none() && self.end_mark.is_none() && self.receive_button.is_none(),
                "受取スクロールは gift_list 専用です"
            );
            ensure!(self.gift_rows.is_empty(), "gift_rows は gift_list 専用です");
            return Ok(());
        }
        ensure!(
            !self.gift_rows.is_empty()
                && self.fields.len() == 1 + usize::from(select_gifts)
                && self.fields.contains_key("free_slots")
                && self.fields.contains_key("selected_total") == select_gifts
                && self.receive_button.is_some() == select_gifts,
            "受取一覧の空き枠または行が未登録です"
        );
        if let Some(receive) = &self.receive_button {
            let [_, top, _, height] = receive.rect;
            ensure!(
                receive.rect != self.title.rect
                    && receive.rect != self.button.rect
                    && self.gift_rows.iter().all(|row| {
                        let [start, end] = row.band;
                        top.saturating_add(height) <= start || end <= top
                    }),
                "選択済みの受取ボタンは一覧の行と別の位置に登録してください"
            );
            marks.push(receive);
        }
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
            ensure!(
                row.checked_button.is_some() == select_gifts,
                "行ごとに選択済みのチェック欄を登録してください"
            );
            if let Some(checked) = &row.checked_button {
                ensure!(
                    checked.rect == row.button.rect,
                    "チェック欄の選択前後の位置が不一致です"
                );
                marks.push(checked);
            }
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
                plan.select_gifts,
            )),
            Policy::Gifts {
                item,
                max_stack,
                max_total,
                select_gifts,
                ..
            } => Some((
                item.clone(),
                (*max_stack).min(max_total.saturating_sub(received)),
                *select_gifts,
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
        let (wanted, limit, select_gifts) = self.gifts.clone().context("受取条件がありません")?;
        let capacity = common["free_slots"].as_u64().context("受取枠が不明です")?;
        let mut seen = BTreeSet::new();
        let mut choice = None;
        let mut checked = None;
        for row in &panel.gift_rows {
            let unchecked = row.button.matches(self, image)?;
            let selected = if select_gifts {
                let selected = row
                    .checked_button
                    .as_ref()
                    .context("選択済みのチェック欄が未登録です")?
                    .matches(self, image)?;
                ensure!(
                    selected != unchecked,
                    "チェック欄の状態が不明または曖昧です"
                );
                selected
            } else {
                ensure!(unchecked, "受取行の位置が変わりました");
                false
            };
            let data = fields(self, image, &row.fields)?;
            let key = data["row"].as_str().context("受取行が不明です")?;
            ensure!(
                !key.trim().is_empty() && seen.insert(key.to_owned()),
                "受取行が重複しています"
            );
            let item = data["item"].as_str().context("受取品が不明です")?;
            let quantity = data["quantity"].as_u64().context("受取数が不明です")?;
            ensure!(quantity > 0, "受取数が0です");
            page.rows.push(serde_json::from_value(data.clone())?);
            if selected {
                ensure!(
                    checked.replace(data.clone()).is_none(),
                    "複数行が選択されています"
                );
            }
            if choice.is_none() && item == wanted && quantity <= u64::from(limit).min(capacity) {
                choice = Some((data, row.button.rect));
            }
        }
        if select_gifts {
            let count = common["selected_total"]
                .as_u64()
                .context("一覧全体の選択数が不明です")?;
            ensure!(
                count == u64::from(checked.is_some()),
                "一覧全体の選択数と表示行が一致しません"
            );
            if let Some(gift) = checked {
                let button = panel
                    .receive_button
                    .as_ref()
                    .context("受取ボタンが未登録です")?;
                ensure!(
                    button.matches(self, image)?,
                    "有効な受取ボタンが確認できません"
                );
                return Ok((
                    serde_json::json!({"screen":"receive_gift","gift":gift,"free_slots":capacity,"selected_total":1}),
                    button.rect,
                ));
            }
            if let Some((gift, rect)) = choice {
                return Ok((
                    serde_json::json!({"screen":"select_gift","gift":gift,"free_slots":capacity,"selected_total":0}),
                    rect,
                ));
            }
        } else if let Some((mut selected, rect)) = choice {
            selected["screen"] = "gift".into();
            selected["free_slots"] = capacity.into();
            return Ok((selected, rect));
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
