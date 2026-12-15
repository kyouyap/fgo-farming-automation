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
#[derive(Clone, Copy, Debug)]
pub struct RefillAp {
    pub current: u32,
    pub cap: u32,
}

impl RefillAp {
    pub fn amounts(self, kind: Fruit, cost: u32, stock: u32) -> Option<(u32, u32)> {
        let gain = match kind {
            Fruit::Bronze => 10,
            Fruit::Silver => self.cap / 2,
            _ => return None,
        };
        if gain == 0 || !(self.current < cost && cost <= self.cap) {
            return None;
        }
        let minimum = (cost - self.current).div_ceil(gain);
        let maximum = (self.cap - self.current).div_ceil(gain).min(stock);
        (minimum <= maximum).then_some((minimum, maximum))
    }

    fn projection(self, kind: Fruit, quantity: u32) -> Option<u32> {
        let gain = match kind {
            Fruit::Bronze => 10,
            Fruit::Silver => self.cap / 2,
            _ => return None,
        };
        self.current.checked_add(gain.checked_mul(quantity)?)
    }
}

pub(crate) fn confirm_amounts(o: &Observation, cost: u32) -> Option<(u32, u32, u32)> {
    let ap = RefillAp {
        current: o.ap?,
        cap: o.ap_cap?,
    };
    let kind = o.selected?;
    let n = o.quantity?;
    let max = o.quantity_max?;
    let (minimum, capacity) = ap.amounts(kind, cost, *o.stock.get(&kind)?)?;
    (o.confirm_at.is_some()
        && max <= capacity
        && (minimum..=max).contains(&n)
        && Some(o.after_ap?) == ap.projection(kind, n))
    .then_some((n, minimum, max))
}

pub fn next(q: &Quest, used: &Usage, o: &Observation) -> Decision {
    if used.pending.is_some() {
        return Wait;
    }
    let remaining = |a: &crate::config::Apple| {
        a.limit
            .saturating_sub(used.counts.get(&a.kind).copied().unwrap_or_default())
    };
    if o.screen == "confirm" {
        let Some(kind) = o.selected.filter(|kind| Some(*kind) == used.selection) else {
            return Stop("回復対象不一致");
        };
        let Some(apple) = q.apples.iter().find(|apple| apple.kind == kind) else {
            return Stop("未許可の回復対象");
        };
        if !q.mirrored {
            return if o.quantity == Some(1) && o.confirm_at.is_some() && remaining(apple) > 0 {
                Act(Intent::Confirm(kind))
            } else {
                Stop("回復確認不一致")
            };
        }
        if !matches!(o.ap_cap, Some(1..=999))
            || q.ap_cap.is_some_and(|cap| o.ap_cap != Some(cap))
            || used.before_stock.is_none()
            || o.stock.get(&kind).copied() != used.before_stock
        {
            return Stop("AP上限または在庫が不一致");
        }
        let Some((n, minimum, max)) = q.ap_cost.and_then(|cost| confirm_amounts(o, cost)) else {
            return Stop("りんごの最大数・使用数・回復後APが不一致");
        };
        let batch_max = apple
            .batch_max
            .map_or(if q.batch_refill { max } else { minimum }, |v| v.get());
        let target = remaining(apple).min(max).min(batch_max);
        if target < minimum {
            return Stop("必要なりんごが回復上限を超過");
        }
        return match n.cmp(&target) {
            std::cmp::Ordering::Less => Act(Intent::IncreaseFruit(target)),
            std::cmp::Ordering::Equal => Act(Intent::Confirm(kind)),
            std::cmp::Ordering::Greater => Stop("りんごの回復上限を超過"),
        };
    }
    if o.screen != "refill" {
        return Stop("AP不足画面ではありません");
    }
    if used.selection.is_some() {
        return Wait;
    }
    for a in q.apples.iter().filter(|a| remaining(a) > 0) {
        if q.mirrored {
            let required = match a.kind {
                Fruit::Bronze => match (o.bronze_required, q.ap_cost) {
                    (Some(n), Some(cost)) if (1..=cost.div_ceil(10)).contains(&n) => n,
                    _ => return Stop("赤銅の必要数不明"),
                },
                Fruit::Silver => 1,
                _ => return Stop("未対応の回復対象"),
            };
            let Some(&stock) = o.stock.get(&a.kind) else {
                return Stop("りんご在庫不明");
            };
            if required > stock.min(remaining(a))
                || a.batch_max.is_some_and(|max| required > max.get())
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
