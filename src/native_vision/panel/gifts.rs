//! Regions in a single gift row cannot borrow an item or a count from another.
use super::*;
use crate::actions::{ExcludedGift, GiftPlan, GiftReview, GiftRow, Policy, Usage};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ScrollSpec {
    pub(super) thumb: Mark,
    x: usize,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) struct Page {
    pub rows: Vec<GiftRow>,
    pub plan: Vec<GiftRow>,
    pub to_y2: Option<usize>,
    /// Rows holding an item that is not registered. Never chosen or counted.
    pub unidentified: usize,
    /// Registered positions below the last entry of a short list.
    pub empty: usize,
    /// Readable rows left on this page, with the reason from the same budget.
    pub excluded: Vec<ExcludedGift>,
    pub review: Option<GiftReview>,
}

use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RowSpec {
    band: [usize; 2],
    pub(super) button: Mark,
    pub(super) checked_button: Option<Mark>,
    pub(super) fields: BTreeMap<String, Field>,
}

impl RowSpec {
    pub(super) fn fields(&self) -> &BTreeMap<String, Field> {
        &self.fields
    }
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
    pub(super) plan: GiftPlan,
    received: u32,
    received_items: BTreeMap<String, u32>,
}

impl Reader<'_> {
    pub(crate) fn select_policy(&mut self, policy: &Policy) {
        let empty = Usage::default();
        self.ember_selection = policy.uses_ember_selection();
        self.remaining_gifts(policy, &empty);
        self.material_budget(policy, &empty);
    }

    pub(crate) fn remaining_gifts(&mut self, policy: &Policy, usage: &Usage) {
        self.gifts = policy.gift_plan().map(|plan| Limits {
            plan: plan.clone(),
            received: policy.gift_count(usage).unwrap_or_default(),
            received_items: usage.received_items.clone(),
        });
    }

    pub(super) fn choose_gift(
        &mut self,
        image: &Pixels,
        panel: &Panel,
        common: Value,
        page: &mut Page,
    ) -> Result<(Value, [usize; 4])> {
        let limits = self.gifts.clone().context("受取条件がありません")?;
        let plan = &limits.plan;
        let select_gifts = plan.select_gifts;
        let max_rows = plan.row_limit();
        let capacity = u32::try_from(common["free_slots"].as_u64().context("受取枠が不明です")?)?;
        let mut seen = BTreeSet::new();
        let mut choice = None;
        ensure!(
            max_rows <= 99 && (select_gifts || max_rows == 1),
            "受取行上限はチェック式で1〜99行です"
        );
        let mut checked = Vec::new();
        let mut planned = Vec::new();
        let mut budget = plan.budget(capacity, limits.received, &limits.received_items)?;
        for row in &panel.gift_rows {
            let unchecked = row.button.matches(self, image)?;
            let checked_mark = match &row.checked_button {
                Some(mark) => mark.matches(self, image)?,
                None => false,
            };
            let mut identified = false;
            if let Some(Field::Choices(items)) = row.fields.get("item") {
                for item in items {
                    identified |= item.mark.matches(self, image)?;
                }
            }
            if !identified && !unchecked && !checked_mark {
                page.empty += 1;
                continue;
            }
            ensure!(page.empty == 0, "受取行の間に読み取れない行があります");
            if !identified {
                ensure!(
                    unchecked && !checked_mark,
                    "登録していない品の行が選択されているか、状態が曖昧です"
                );
                page.unidentified += 1;
                continue;
            }
            let selected = if select_gifts {
                let selected = checked_mark;
                ensure!(
                    selected != unchecked,
                    "チェック欄の状態が不明または曖昧です"
                );
                selected
            } else {
                ensure!(unchecked, "受取行の位置が変わりました");
                false
            };
            let gift: GiftRow = serde_json::from_value(fields(self, image, &row.fields)?)?;
            ensure!(
                !gift.row.trim().is_empty() && seen.insert(gift.row.clone()),
                "受取行が重複しています"
            );
            ensure!(
                !gift.item.trim().is_empty() && gift.quantity > 0,
                "受取品・個数が不明です"
            );
            page.rows.push(gift.clone());
            if selected {
                ensure!(choice.is_none(), "受取の選択順序が一致しません");
                checked.push(gift.clone());
            }
            let verdict = if planned.len() >= max_rows as usize {
                Err("一度に受け取る行数の上限です")
            } else {
                budget.take(&gift)
            };
            match verdict {
                Ok(()) => {
                    planned.push(gift.clone());
                    if !selected && choice.is_none() {
                        choice = Some((gift, row.button.rect));
                    }
                }
                Err(reason) => {
                    ensure!(!selected, "条件外の受取行が選択されています");
                    page.excluded.push(ExcludedGift {
                        row: gift.row,
                        item: gift.item,
                        quantity: gift.quantity,
                        reason: reason.into(),
                    });
                }
            }
        }
        page.review = Some(plan.review(
            capacity,
            limits.received,
            &limits.received_items,
            &planned,
            page.excluded.clone(),
            u32::try_from(page.unidentified)?,
        ));
        if select_gifts {
            use crate::actions::Screen;
            let count = common["selected_total"]
                .as_u64()
                .context("一覧全体の選択数が不明です")?;
            ensure!(
                count == checked.len() as u64,
                "一覧全体の選択数と表示行が一致しません"
            );
            page.plan.clone_from(&planned);
            if let Some(last) = planned.pop() {
                let receive = Screen::ReceiveGift {
                    previous_gifts: planned,
                    gift: last,
                    free_slots: capacity,
                    selected_total: u32::try_from(count)?,
                };
                self.require_result(&receive)?;
                if let Some((gift, rect)) = choice {
                    let pick = Screen::SelectGift {
                        previous_gifts: checked,
                        gift,
                        free_slots: capacity,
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
        } else if let Some((gift, rect)) = choice {
            let mut selected = serde_json::to_value(gift)?;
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
        ensure!(
            !(scroll && (end || page.empty > 0)),
            "一覧の末尾と移動位置が重複しています"
        );
        // Moving on needs the identity of every row, or the overlap between
        // two pages could not prove that nothing was skipped.
        ensure!(
            page.unidentified == 0 || capacity == 0,
            "受け取れる行がなく、登録していない品の行があります。item に登録すると一覧を移動できます"
        );
        // All visible rows and the selection total were verified above.
        // A zero capacity is terminal even when there are more pages.
        if end || capacity == 0 {
            return Ok((
                serde_json::json!({"screen":"gift_end","free_slots":capacity}),
                panel.button.rect,
            ));
        }
        // Another page cannot help once no item's smallest stack fits.
        ensure!(
            budget.has_space(),
            "受け取れる残りの上限または空き枠がありません（{}）",
            budget.shortage()
        );
        let spec = panel
            .scroll
            .as_ref()
            .filter(|_| scroll)
            .context("対象の受取行が見つかりません")?;
        let top = panel.gift_rows.first().context("先頭行がありません")?;
        let last = panel.gift_rows.last().context("末尾行がありません")?;
        page.to_y2 = Some(top.band[0] + top.band[1]);
        Ok((
            serde_json::json!({"screen":"scroll_gifts","rows":page.rows,"free_slots":capacity}),
            [spec.x, last.band[0], 0, last.band[1] - last.band[0]],
        ))
    }
}
