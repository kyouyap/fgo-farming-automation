use crate::{
    Decision,
    Decision::*,
    Intent,
    config::{Fruit, Quest},
    mash::{self, ApRecoveryItem},
    vision::Observation,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Usage {
    pub counts: HashMap<Fruit, u32>,
    pub selection: Option<Fruit>,
    pub pending: Option<Fruit>,
    #[serde(default)]
    pub pending_quantity: Option<u32>,
    pub before_ap: Option<u32>,
    pub before_stock: Option<u32>,
}
pub fn item_key(kind: Fruit) -> &'static str {
    mash::ap_recovery_template(match kind {
        Fruit::Bronze => ApRecoveryItem::Copper,
        Fruit::Blue => ApRecoveryItem::Bronze,
        Fruit::Silver => ApRecoveryItem::Silver,
        Fruit::Gold => ApRecoveryItem::Gold,
    })
    .template_key
}
pub fn verified_amount(o: &Observation, kind: Fruit, cost: u32) -> Option<u32> {
    let ap = o.ap?;
    let gain = match kind {
        Fruit::Bronze => 10,
        Fruit::Silver => 71,
        _ => return None,
    };
    let n = cost.checked_sub(ap)?.div_ceil(gain);
    ((1..=4).contains(&n)
        && n <= *o.stock.get(&kind)?
        && Some(n) == o.quantity
        && o.after_ap == ap.checked_add(n * gain))
    .then_some(n)
}
// JP AP40: check the visible maximum against stock and AP capacity.
pub fn batch_range(o: &Observation) -> Option<(u32, u32)> {
    let ap = o.ap?;
    let n = o.quantity?;
    let kind = o.selected?;
    let stock = *o.stock.get(&kind)?;
    let gain: u32 = match kind {
        Fruit::Bronze => 10,
        Fruit::Silver => 71,
        _ => return None,
    };
    if ap >= 40 || o.confirm_at.is_none() {
        return None;
    }
    let max = o.quantity_max?;
    let cap = (142u32 - ap).div_ceil(gain).min(stock);
    (max <= cap
        && ((40 - ap).div_ceil(gain)..=max).contains(&n)
        && o.after_ap == Some(ap + gain * n))
    .then_some((n, max))
}

pub fn next(q: &Quest, used: &Usage, o: &Observation) -> Decision {
    if used.pending.is_some() {
        return Wait;
    }
    let available =
        |a: &crate::config::Apple| used.counts.get(&a.kind).copied().unwrap_or_default() < a.limit;
    if o.screen == "confirm" {
        let Some(kind) = o.selected else {
            return Stop("回復対象不明");
        };
        if q.mirrored
            && !(matches!((o.ap, q.ap_cost), (Some(ap), Some(cost)) if ap < cost)
                && used.before_stock.is_some()
                && o.stock.get(&kind).copied() == used.before_stock)
        {
            return Stop("AP不足または在庫を確認できません");
        }
        if q.batch_refill && q.mirrored && used.selection == Some(kind) {
            let remaining = q.apples.iter().find(|a| a.kind == kind).map_or(0, |a| {
                a.limit
                    .saturating_sub(*used.counts.get(&kind).unwrap_or(&0))
            });
            let Some((n, max)) = batch_range(o) else {
                return Stop("りんごの最大数・使用数・回復後APが不一致");
            };
            let target = remaining.min(max);
            return match n.cmp(&target) {
                std::cmp::Ordering::Less => Act(Intent::IncreaseFruit(target)),
                std::cmp::Ordering::Equal => Act(Intent::Confirm(kind)),
                std::cmp::Ordering::Greater => Stop("りんごの残り予算を超過"),
            };
        }
        let amount = if q.mirrored {
            verified_amount(o, kind, q.ap_cost.unwrap_or_default())
        } else {
            o.quantity.filter(|n| *n == 1)
        };
        if used.selection == Some(kind)
            && o.confirm_at.is_some()
            && q.apples.iter().any(|a| {
                a.kind == kind
                    && amount.is_some_and(|n| {
                        n <= a
                            .limit
                            .saturating_sub(*used.counts.get(&kind).unwrap_or(&0))
                    })
            })
        {
            return Act(Intent::Confirm(kind));
        }
        return Stop("回復確認不一致");
    }
    if o.screen != "refill" {
        return Stop("AP不足画面ではありません");
    }
    if used.selection.is_some() {
        return Wait;
    }
    for a in q.apples.iter().filter(|a| available(a)) {
        if q.mirrored && a.kind == Fruit::Bronze {
            let (Some(n @ 1..=4), Some(stock)) = (o.bronze_required, o.stock.get(&a.kind)) else {
                return Stop("赤銅の必要数不明");
            };
            if n > *stock
                || n > a
                    .limit
                    .saturating_sub(*used.counts.get(&a.kind).unwrap_or(&0))
            {
                continue;
            }
        }
        match o.stock.get(&a.kind) {
            Some(0) => continue,
            Some(_) if o.items.contains_key(&a.kind) => return Act(Intent::Apple(a.kind)),
            _ => return Stop("りんご在庫・対象不明"),
        }
    }
    Stop("AP不足・りんご上限")
}
