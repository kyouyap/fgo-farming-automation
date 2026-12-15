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
    pub plan: Vec<GiftRow>,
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
        if let Some(total) = self.fields.get("selected_total") {
            let mut occupied = vec![
                materials::rect(self.title.rect),
                materials::rect(self.button.rect),
            ];
            occupied.extend(materials::scalar_rects(&self.fields["free_slots"])?);
            occupied.extend(self.gift_rows.iter().map(|row| {
                let [top, bottom] = row.band;
                Rect(0, top, width, bottom.saturating_sub(top))
            }));
            occupied.extend(
                self.receive_button
                    .iter()
                    .map(|button| materials::rect(button.rect)),
            );
            materials::independent_count(
                total,
                &occupied,
                "受取一覧全体の選択数は一覧の行・空き枠・ボタンと別の範囲に登録してください",
            )?;
        }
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
impl Panel {
    pub(super) fn validate_gift_result(&self, size: [usize; 2]) -> Result<()> {
        if self.screen != "gift_result"
            || (!self.fields.contains_key("rows") && !self.fields.contains_key("row_count"))
        {
            return Ok(());
        }
        let Some(Field::Rows(rows)) = self.fields.get("rows") else {
            anyhow::bail!("複数行の受取結果には rows が必要です");
        };
        let count = self
            .fields
            .get("row_count")
            .context("複数行の受取結果には row_count が必要です")?;
        ensure!(
            self.fields.len() == 2
                && (2..=99).contains(&rows.len())
                && count.accepts(&serde_json::json!(rows.len())),
            "受取結果の row_count と登録行数が一致しません"
        );
        let regions = [self.title.rect, self.button.rect].map(|[x, y, w, h]| Rect(x, y, w, h));
        let count_bounds = receipt_field_bounds(count, true, size)?;
        ensure!(
            regions
                .iter()
                .all(|&region| !materials::overlaps(region, count_bounds)),
            "受取結果の row_count は見出しやボタンと別の範囲に登録してください"
        );
        let mut used = Vec::from(regions);
        used.push(count_bounds);
        for row in rows {
            ensure!(
                row.len() == 3,
                "受取結果の行には row・item・quantity が必要です"
            );
            let columns = [("row", false), ("item", false), ("quantity", true)]
                .into_iter()
                .map(|(key, numeric)| {
                    receipt_field_bounds(
                        row.get(key)
                            .with_context(|| format!("受取結果の {key} が未登録です"))?,
                        numeric,
                        size,
                    )
                })
                .collect::<Result<Vec<_>>>()?;
            ensure!(
                columns.iter().enumerate().all(|(i, &column)| columns[..i]
                    .iter()
                    .all(|&previous| !materials::overlaps(column, previous))),
                "受取結果の同じ行の項目には別の画像範囲が必要です"
            );
            let bounds = columns.into_iter().reduce(combine_receipt_regions).unwrap();
            ensure!(
                used.iter()
                    .all(|&previous| !materials::overlaps(previous, bounds)),
                "受取結果の行・件数・見出し・ボタンには重ならない画像範囲が必要です"
            );
            used.push(bounds);
        }
        Ok(())
    }
}

fn receipt_field_bounds(field: &Field, numeric: bool, [width, height]: [usize; 2]) -> Result<Rect> {
    let regions: Vec<_> = match field {
        Field::Choices(choices)
            if choices.iter().all(|choice| {
                if numeric {
                    choice
                        .value
                        .as_u64()
                        .is_some_and(|n| (1..=u64::from(u32::MAX)).contains(&n))
                } else {
                    choice
                        .value
                        .as_str()
                        .is_some_and(|name| !name.trim().is_empty())
                }
            }) =>
        {
            choices.iter().map(|choice| choice.mark.rect).collect()
        }
        Field::Digits(rect) if numeric => vec![*rect],
        _ => anyhow::bail!("受取結果の行または件数を照合できません"),
    };
    let mut bounds = None;
    for [x, y, w, h] in regions {
        ensure!(
            w > 0 && w <= width && h > 0 && h <= height && x <= width - w && y <= height - h,
            "受取結果の画像範囲が不正です"
        );
        let rect = Rect(x, y, w, h);
        bounds = Some(bounds.map_or(rect, |previous| combine_receipt_regions(previous, rect)));
    }
    bounds.context("受取結果の画像範囲がありません")
}

fn combine_receipt_regions(a: Rect, b: Rect) -> Rect {
    let (left, top) = (a.0.min(b.0), a.1.min(b.1));
    let ((a_right, a_bottom), (b_right, b_bottom)) = (a.end(), b.end());
    Rect(
        left,
        top,
        a_right.max(b_right) - left,
        a_bottom.max(b_bottom) - top,
    )
}

#[derive(Clone)]
pub(super) struct Limits {
    item: String,
    stack: u32,
    remaining: u32,
    pub(super) checkbox: bool,
    pub(super) max_rows: u32,
}

impl Reader<'_> {
    pub(crate) fn select_policy(&mut self, policy: &Policy) {
        self.remaining_gifts(policy, 0);
        self.material_budget(policy, &Default::default());
    }

    pub(crate) fn remaining_gifts(&mut self, policy: &Policy, received: u32) {
        let (item, stack, total) = match policy {
            Policy::Lottery {
                on_full: Some(plan),
                ..
            } => (&plan.item, plan.max_stack, plan.max_total),
            Policy::Gifts {
                item,
                max_stack,
                max_total,
                ..
            } => (item, *max_stack, *max_total),
            _ => {
                self.gifts = None;
                return;
            }
        };
        self.gifts = Some(Limits {
            item: item.clone(),
            stack,
            remaining: total.saturating_sub(received),
            checkbox: policy.selects_gifts(),
            max_rows: policy.gift_rows(),
        });
    }

    pub(super) fn choose_gift(
        &mut self,
        image: &Pixels,
        panel: &Panel,
        common: Value,
        page: &mut Page,
    ) -> Result<(Value, [usize; 4])> {
        let Limits {
            item: wanted,
            stack,
            remaining,
            checkbox: select_gifts,
            max_rows,
        } = self.gifts.clone().context("受取条件がありません")?;
        let capacity = common["free_slots"].as_u64().context("受取枠が不明です")?;
        let mut seen = BTreeSet::new();
        let mut choice = None;
        ensure!(
            max_rows <= 99 && (select_gifts || max_rows == 1),
            "受取行上限はチェック式で1〜99行です"
        );
        let mut checked = Vec::new();
        let mut planned = Vec::new();
        let mut available = capacity.min(u64::from(remaining));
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
                ensure!(choice.is_none(), "受取の選択順序が一致しません");
                checked.push(data.clone());
            }
            if item == wanted
                && quantity <= available.min(u64::from(stack))
                && planned.len() < max_rows as usize
            {
                available -= quantity;
                planned.push(data.clone());
                if !selected && choice.is_none() {
                    choice = Some((data, row.button.rect));
                }
            } else {
                ensure!(!selected, "条件外の受取行が選択されています");
            }
        }
        if select_gifts {
            use crate::actions::Screen;
            let count = common["selected_total"]
                .as_u64()
                .context("一覧全体の選択数が不明です")?;
            ensure!(
                count == checked.len() as u64,
                "一覧全体の選択数と表示行が一致しません"
            );
            if max_rows > 1 {
                page.plan = serde_json::from_value(Value::Array(planned.clone()))?;
            }
            if let Some(last) = planned.pop() {
                let receive = Screen::ReceiveGift {
                    previous_gifts: serde_json::from_value(Value::Array(planned))?,
                    gift: serde_json::from_value(last)?,
                    free_slots: u32::try_from(capacity)?,
                    selected_total: u32::try_from(count)?,
                };
                self.require_result(&receive)?;
                if let Some((gift, rect)) = choice {
                    let pick = Screen::SelectGift {
                        previous_gifts: serde_json::from_value(Value::Array(checked))?,
                        gift: serde_json::from_value(gift)?,
                        free_slots: u32::try_from(capacity)?,
                        selected_total: u32::try_from(count)?,
                    };
                    return Ok((serde_json::to_value(pick)?, rect));
                }
                let button = panel
                    .receive_button
                    .as_ref()
                    .context("受取ボタンが未登録です")?;
                ensure!(
                    button.matches(self, image)?,
                    "有効な受取ボタンが確認できません"
                );
                return Ok((serde_json::to_value(receive)?, button.rect));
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
