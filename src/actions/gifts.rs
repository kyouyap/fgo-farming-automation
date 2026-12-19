use super::{GiftRow, Policy, Screen, Usage, debit, zero};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GiftPlan {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub select_gifts: bool,
    #[serde(default, skip_serializing_if = "zero")]
    pub max_gift_rows: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub max_scrolls: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_stack: Option<u32>,
    pub max_total: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<GiftItemLimit>>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GiftItemLimit {
    pub item: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_stack: Option<u32>,
    pub max_stack: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_total: Option<u32>,
}

/// What one gift list page would receive and why each other row is left.
/// Built by the same pass that plans the rows, so the reasons cannot drift.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub struct GiftReview {
    pub free_slots: u32,
    pub planned: Vec<GiftRow>,
    pub planned_total: u32,
    pub remaining_slots: u32,
    pub excluded: Vec<ExcludedGift>,
    pub unregistered: u32,
    pub limits: Vec<ItemBudget>,
    pub total: TotalBudget,
}

#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub struct ExcludedGift {
    pub row: String,
    pub item: String,
    pub quantity: u32,
    pub reason: String,
}

#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub struct ItemBudget {
    pub item: String,
    pub min_stack: u32,
    pub max_stack: u32,
    pub received: u32,
    pub planned: u32,
    pub max_total: u32,
}

#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
pub struct TotalBudget {
    pub received: u32,
    pub planned: u32,
    pub max_total: u32,
}

impl GiftPlan {
    fn names(&self) -> Vec<&str> {
        match &self.items {
            Some(items) => items.iter().map(|rule| rule.item.as_str()).collect(),
            None => self.item.as_deref().into_iter().collect(),
        }
    }

    fn quantity_of(rows: &[GiftRow], item: &str) -> u32 {
        rows.iter()
            .filter(|row| row.item == item)
            .fold(0, |sum, row| sum.saturating_add(row.quantity))
    }

    pub(crate) fn review(
        &self,
        free_slots: u32,
        received: u32,
        received_items: &BTreeMap<String, u32>,
        planned: &[GiftRow],
        excluded: Vec<ExcludedGift>,
        unregistered: u32,
    ) -> GiftReview {
        let planned_total = planned
            .iter()
            .fold(0u32, |sum, row| sum.saturating_add(row.quantity));
        let limits = self
            .names()
            .into_iter()
            .filter_map(|item| {
                let (min_stack, max_stack, max_total) = self.limits(item)?;
                Some(ItemBudget {
                    item: item.to_owned(),
                    min_stack,
                    max_stack,
                    received: if self.items.is_some() {
                        received_items.get(item).copied().unwrap_or(0)
                    } else {
                        received
                    },
                    planned: Self::quantity_of(planned, item),
                    max_total,
                })
            })
            .collect();
        GiftReview {
            free_slots,
            planned: planned.to_vec(),
            planned_total,
            remaining_slots: free_slots.saturating_sub(planned_total),
            excluded,
            unregistered,
            limits,
            total: TotalBudget {
                received,
                planned: planned_total,
                max_total: self.max_total,
            },
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if let Some(items) = &self.items {
            let mut names = BTreeSet::new();
            ensure!(
                self.select_gifts
                    && self.item.is_none()
                    && self.max_stack.is_none()
                    && self.row_limit() <= 99
                    && items.len() >= 2
                    && items.iter().all(|rule| {
                        let min = rule.min_stack.unwrap_or(1);
                        !rule.item.trim().is_empty()
                            && names.insert(&rule.item)
                            && (1..=rule.max_stack.min(self.max_total)).contains(&min)
                            && rule.max_total.is_none_or(|max| max >= min)
                    }),
                "複数品目の受取には重複のない items とチェック式の品目別上限が必要です"
            );
        } else {
            ensure!(
                self.item
                    .as_ref()
                    .is_some_and(|item| !item.trim().is_empty())
                    && self.max_stack.is_some_and(|max| max > 0),
                "受取には item と max_stack が必要です"
            );
        }
        ensure!(self.max_total > 0, "受取総数の上限が必要です");
        Ok(())
    }

    pub(crate) fn row_limit(&self) -> u32 {
        self.max_gift_rows.max(1)
    }

    fn limits(&self, item: &str) -> Option<(u32, u32, u32)> {
        if let Some(items) = &self.items {
            let rule = items.iter().find(|rule| rule.item == item)?;
            Some((
                rule.min_stack.unwrap_or(1),
                rule.max_stack,
                rule.max_total.unwrap_or(self.max_total),
            ))
        } else {
            (self.item.as_deref() == Some(item)).then_some((
                1,
                self.max_stack.unwrap_or(0),
                self.max_total,
            ))
        }
    }

    pub(crate) fn contains(&self, item: &str) -> bool {
        self.limits(item).is_some()
    }

    pub(crate) fn budget(
        &self,
        slots: u32,
        received: u32,
        received_items: &BTreeMap<String, u32>,
    ) -> Result<GiftBudget<'_>> {
        let mixed_counts_valid = || {
            received_items.iter().try_fold(0u32, |sum, (item, &count)| {
                let (_, _, limit) = self.limits(item)?;
                (1..=limit).contains(&count).then_some(())?;
                sum.checked_add(count)
            }) == Some(received)
        };
        ensure!(
            if self.items.is_some() {
                mixed_counts_valid()
            } else {
                received_items.is_empty()
            },
            "品目別受取数が台帳の合計と一致しません"
        );
        Ok(GiftBudget {
            plan: self,
            slots,
            received_items: received_items.clone(),
            received,
        })
    }
}

pub(crate) struct GiftBudget<'a> {
    plan: &'a GiftPlan,
    slots: u32,
    received_items: BTreeMap<String, u32>,
    received: u32,
}

impl GiftBudget<'_> {
    fn check(&self, item: &str, quantity: u32) -> Result<(), &'static str> {
        let (min, stack, total) = self.plan.limits(item).ok_or("受取対象が一致しません")?;
        if !(min..=stack).contains(&quantity) {
            return Err("1行の受取個数が範囲外です");
        }
        if quantity > self.slots {
            return Err("受取の空き枠が不足しています");
        }
        if quantity > self.plan.max_total.saturating_sub(self.received) {
            return Err("数量または累積上限");
        }
        let used = self.received_items.get(item).copied().unwrap_or(0);
        if quantity > total.saturating_sub(used) {
            return Err("品目別の累積上限");
        }
        Ok(())
    }

    fn permits(&self, item: &str, quantity: u32) -> bool {
        self.check(item, quantity).is_ok()
    }

    /// Why no registered item fits: every item and total count, and the slots.
    pub(crate) fn shortage(&self) -> String {
        let mut parts: Vec<String> = self
            .plan
            .names()
            .into_iter()
            .filter_map(|item| {
                let (_, _, total) = self.plan.limits(item)?;
                let used = if self.plan.items.is_some() {
                    self.received_items.get(item).copied().unwrap_or(0)
                } else {
                    self.received
                };
                Some(format!("{item} {used}/{total}"))
            })
            .collect();
        parts.push(format!("合計 {}/{}", self.received, self.plan.max_total));
        parts.push(format!("空き枠 {}", self.slots));
        parts.join("、")
    }

    pub(crate) fn has_space(&self) -> bool {
        if let Some(items) = &self.plan.items {
            items
                .iter()
                .any(|rule| self.permits(&rule.item, rule.min_stack.unwrap_or(1)))
        } else {
            self.plan
                .item
                .as_deref()
                .is_some_and(|item| self.permits(item, 1))
        }
    }

    pub(crate) fn take(&mut self, gift: &GiftRow) -> Result<(), &'static str> {
        self.check(&gift.item, gift.quantity)?;
        self.slots -= gift.quantity;
        self.received += gift.quantity;
        if self.plan.items.is_some() {
            *self.received_items.entry(gift.item.clone()).or_default() += gift.quantity;
        }
        Ok(())
    }

    fn record(self, policy: &Policy, usage: &mut Usage) {
        if matches!(policy, Policy::Lottery { .. }) {
            usage.received = Some(self.received);
        } else {
            usage.count = self.received;
        }
        usage.received_items = self.received_items;
    }
}

impl Policy {
    pub(crate) fn gift_plan(&self) -> Option<&GiftPlan> {
        match self {
            Self::Gifts(plan) => Some(plan),
            Self::Lottery { on_full, .. } => on_full.as_ref(),
            _ => None,
        }
    }

    pub(crate) fn gift_count(&self, state: &Usage) -> Option<u32> {
        match self {
            Self::Gifts(_) => Some(state.count),
            Self::Lottery {
                on_full: Some(_), ..
            } => state.received,
            _ => None,
        }
    }

    pub(crate) fn selects_gifts(&self) -> bool {
        self.gift_plan().is_some_and(|plan| plan.select_gifts)
    }

    pub(super) fn review_gift_checkbox(&self, screen: &Screen, state: &mut Usage) -> Result<()> {
        let (gift, previous, slots, selected) = match screen {
            Screen::SelectGift {
                gift,
                previous_gifts,
                free_slots,
                selected_total,
            }
            | Screen::ReceiveGift {
                gift,
                previous_gifts,
                free_slots,
                selected_total,
            } => (gift, previous_gifts, *free_slots, *selected_total),
            _ => bail!("受取のチェック状態が不明です"),
        };
        let plan = self
            .gift_plan()
            .filter(|plan| plan.select_gifts)
            .context("チェック式の受取が無効です")?;
        let received = self
            .gift_count(state)
            .context("満杯画面からの移動が未確認です")?;
        let selecting = matches!(screen, Screen::SelectGift { .. });
        let rows = previous.iter().chain(std::iter::once(gift));
        let expected = rows.clone().take(previous.len() + usize::from(!selecting));
        ensure!(
            plan.row_limit() <= 99
                && previous.len() < plan.row_limit() as usize
                && selected as usize == expected.clone().count()
                && expected.eq(state.previous_gifts.iter().chain(&state.selected_gift))
                && (state.previous_gifts.is_empty() || state.selected_gift.is_some()),
            "受取行と予約の順序・件数が一致しません"
        );
        let mut seen = BTreeSet::new();
        let mut budget = plan.budget(slots, received, &state.received_items)?;
        for row in rows {
            ensure!(
                !row.row.trim().is_empty() && seen.insert(&row.row),
                "受取行が不明または重複しています"
            );
            budget.take(row).map_err(anyhow::Error::msg)?;
        }
        if selecting {
            if let Some(prior) = state.selected_gift.replace(gift.clone()) {
                state.previous_gifts.push(prior);
            }
        } else {
            budget.record(self, state);
            state.selected_gift = None;
            state.previous_gifts.clear();
        }
        Ok(())
    }

    pub(super) fn review_gift_scroll(
        &self,
        rows: &[GiftRow],
        slots: u32,
        state: &mut Usage,
    ) -> Result<()> {
        let plan = self
            .gift_plan()
            .context("受取一覧の移動が許可されていません")?;
        let received = self
            .gift_count(state)
            .context("満杯画面からの移動が未確認です")?;
        let budget = plan.budget(slots, received, &state.received_items)?;
        // Reading still reports the page as scrollable, so detection and
        // arrival checks are unchanged. Only the move itself is refused.
        ensure!(
            budget.has_space(),
            "受け取れる残りの上限または空き枠がありません（{}）",
            budget.shortage()
        );
        let mut seen = BTreeSet::new();
        ensure!(
            (1..=100).contains(&plan.max_scrolls)
                && rows.len() >= 2
                && rows.iter().all(|row| !row.row.trim().is_empty()
                    && seen.insert(&row.row)
                    && !row.item.trim().is_empty()
                    && row.quantity > 0
                    && !budget.permits(&row.item, row.quantity)),
            "受取対象・空き枠・移動条件が不正です"
        );
        debit(&mut state.scrolls, 1, plan.max_scrolls)
    }

    pub(super) fn review_direct_gift(
        &self,
        gift: &GiftRow,
        slots: u32,
        state: &mut Usage,
    ) -> Result<()> {
        let plan = self
            .gift_plan()
            .filter(|plan| !plan.select_gifts)
            .context("直接受取が無効です")?;
        let received = self
            .gift_count(state)
            .context("満杯画面からの移動が未確認です")?;
        let mut budget = plan.budget(slots, received, &state.received_items)?;
        ensure!(!gift.row.trim().is_empty(), "受取行が不明です");
        budget.take(gift).map_err(anyhow::Error::msg)?;
        budget.record(self, state);
        Ok(())
    }
}
