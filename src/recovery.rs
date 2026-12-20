use crate::{
    Decision,
    Decision::*,
    Intent,
    config::{Apple, Fruit, Quest},
    mash::{self, ApRecoveryItem},
    mirror::Geometry,
    vision::{CaptureOrigins, Observation},
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, time::Duration};

pub(crate) const NATURAL_AP_TIMEOUT: &str = "AP自然回復の待機上限";

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct RepeatAp {
    pub current: u32,
    pub cap: u32,
    pub cost: u32,
}

impl RepeatAp {
    pub(crate) fn valid(self) -> bool {
        (1..=999).contains(&self.cap) && (1..=self.cap).contains(&self.cost) && self.current <= 9999
    }
}

#[derive(Default)]
pub(crate) enum NaturalWait {
    #[default]
    Ready,
    Polling {
        geometry: Geometry,
        origins: CaptureOrigins,
        cap: Option<u32>,
    },
    Recovered,
    TimedOut,
}

impl NaturalWait {
    pub(crate) fn polling(&self) -> bool {
        matches!(self, Self::Polling { .. })
    }

    pub(crate) fn decide(
        &mut self,
        q: &Quest,
        used: &Usage,
        o: &Observation,
        elapsed: Duration,
    ) -> Option<Decision> {
        let timeout = Duration::from_secs(q.natural_ap_wait_secs?.get().into());
        let shortage = matches!(o.screen.as_str(), "refill_top" | "refill");
        match self {
            Self::Ready if shortage && used.pending.is_none() && used.selection.is_none() => {
                if o.geometry.window == 0 || o.refill_close_at.is_none() {
                    return Some(Stop("AP回復の閉じるボタン不明"));
                }
                let Some(origins) = o.capture_origins.clone() else {
                    return Some(Stop("AP回復の画面位置不明"));
                };
                *self = Self::Polling {
                    geometry: o.geometry.clone(),
                    origins,
                    cap: q.ap_cap,
                };
                Some(Act(Intent::CloseRefill))
            }
            Self::Polling {
                geometry,
                origins,
                cap,
            } => {
                if o.geometry != *geometry || o.capture_origins.as_ref() != Some(origins) {
                    return Some(Stop("AP自然回復待機中に画面位置が変わりました"));
                }
                let ap = match o.screen.as_str() {
                    "refill_top" | "refill" | "loading" | "unknown" => None,
                    "repeat" => o.repeat_ap.filter(|ap| ap.valid()),
                    _ => return Some(Stop("AP自然回復待機中に連続出撃画面から変わりました")),
                };
                let Some(ap) = ap else {
                    return Some(if elapsed >= timeout {
                        Stop(NATURAL_AP_TIMEOUT)
                    } else {
                        Wait
                    });
                };
                if q.ap_cost != Some(ap.cost) || cap.is_some_and(|cap| cap != ap.cap) {
                    return Some(Stop("連続出撃画面のAP消費量・上限が不一致"));
                }
                *cap = Some(ap.cap);
                if ap.current >= ap.cost && elapsed >= timeout {
                    Some(Stop(NATURAL_AP_TIMEOUT))
                } else if ap.current >= ap.cost {
                    *self = Self::Recovered;
                    Some(Act(Intent::RetryRepeat))
                } else if elapsed < timeout {
                    Some(Wait)
                } else if q.apples.iter().any(|apple| remaining(apple, used) > 0) {
                    *self = Self::TimedOut;
                    Some(Act(Intent::RetryRepeat))
                } else {
                    Some(Stop(NATURAL_AP_TIMEOUT))
                }
            }
            Self::Recovered if shortage => Some(Stop("連続出撃の再試行後もAPが不足しています")),
            _ => None,
        }
    }
}

pub(crate) fn remaining(apple: &Apple, used: &Usage) -> u32 {
    apple
        .limit
        .saturating_sub(used.counts.get(&apple.kind).copied().unwrap_or_default())
}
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
impl Usage {
    pub fn refilled_before_first_departure(&self, departure: u64) -> bool {
        // Only these two fruits were supported by mirrored journals before
        // PrepareRepeat. A legacy single-item Gold or Blue was a normal start.
        departure == 0
            && self.before_ap.is_some()
            && [Fruit::Bronze, Fruit::Silver]
                .iter()
                .any(|kind| self.counts.get(kind).is_some_and(|&n| n > 0))
    }
}

pub fn item_key(kind: Fruit) -> &'static str {
    mash::ap_recovery_template(match kind {
        Fruit::Bronze => ApRecoveryItem::Copper,
        Fruit::Blue => ApRecoveryItem::Bronze,
        Fruit::Silver => ApRecoveryItem::Silver,
        Fruit::Gold => ApRecoveryItem::Gold,
        Fruit::Quartz => ApRecoveryItem::Rainbow,
    })
    .template_key
}
#[derive(Clone, Copy, Debug)]
pub struct RefillAp {
    pub current: u32,
    pub cap: u32,
}

pub(crate) fn gain(kind: Fruit, cap: u32) -> u32 {
    match kind {
        Fruit::Bronze => 10,
        Fruit::Blue => 40,
        Fruit::Silver => cap.div_ceil(2),
        Fruit::Gold | Fruit::Quartz => cap,
    }
}
impl RefillAp {
    pub fn amounts(self, kind: Fruit, cost: u32, stock: u32) -> Option<(u32, u32)> {
        let gain = gain(kind, self.cap);
        if gain == 0 || !(self.current < cost && cost <= self.cap) {
            return None;
        }
        let minimum = (cost - self.current).div_ceil(gain);
        let maximum = (self.cap - self.current).div_ceil(gain).min(stock);
        (minimum <= maximum).then_some((minimum, maximum))
    }

    fn projection(self, kind: Fruit, quantity: u32) -> Option<u32> {
        let gain = gain(kind, self.cap);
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
    let (max, stock) = if o.compact_gold {
        if kind != Fruit::Gold || n != 1 || o.quantity_max.is_some() || !o.stock.is_empty() {
            return None;
        }
        // No counter is rendered; this prompt explicitly offers just one.
        (1, 1)
    } else {
        (o.quantity_max?, *o.stock.get(&kind)?)
    };
    let (minimum, capacity) = ap.amounts(kind, cost, stock)?;
    (o.confirm_at.is_some()
        && max <= capacity
        && (minimum..=max).contains(&n)
        && Some(o.after_ap?) == ap.projection(kind, n))
    .then_some((n, minimum, max))
}

pub fn short_budget_fruit(reason: &str) -> Option<Fruit> {
    [
        ("[AP_REMAINDER_BRONZE]", Fruit::Bronze),
        ("[AP_REMAINDER_BLUE]", Fruit::Blue),
        ("[AP_REMAINDER_SILVER]", Fruit::Silver),
    ]
    .into_iter()
    .find_map(|(prefix, kind)| reason.starts_with(prefix).then_some(kind))
}

pub fn next(q: &Quest, used: &Usage, o: &Observation) -> Decision {
    choose(q, used, o, &[])
}
pub(crate) fn choose(q: &Quest, used: &Usage, o: &Observation, empty: &[Fruit]) -> Decision {
    if q.apples.iter().any(|a| {
        a.kind == Fruit::Quartz
            && (!q.allow_quartz || !q.mirrored || !q.confirm_departure || a.batch_max.is_some())
    }) {
        return Stop("聖晶石の個別承認設定がありません");
    }
    if used.pending.is_some() {
        return Wait;
    }
    if o.screen == "confirm" {
        let Some(kind) = o.selected.filter(|kind| Some(*kind) == used.selection) else {
            return Stop("回復対象不一致");
        };
        let Some(apple) = q.apples.iter().find(|apple| apple.kind == kind) else {
            return Stop("未許可の回復対象");
        };
        if !q.mirrored {
            return if o.quantity == Some(1) && o.confirm_at.is_some() && remaining(apple, used) > 0
            {
                Act(Intent::Confirm(kind))
            } else {
                Stop("回復確認不一致")
            };
        }
        if !matches!(o.ap_cap, Some(1..=999))
            || q.ap_cap.is_some_and(|cap| o.ap_cap != Some(cap))
            || !used.before_stock.is_some_and(|stock| stock > 0)
            || (o.compact_gold && (kind != Fruit::Gold || used.before_ap.is_some_and(|ap| o.ap != Some(ap))))
            || (!o.compact_gold && o.stock.get(&kind).copied() != used.before_stock)
        {
            return Stop("AP上限または在庫が不一致");
        }
        let Some((n, minimum, max)) = q.ap_cost.and_then(|cost| confirm_amounts(o, cost)) else {
            return Stop("りんごの最大数・使用数・回復後APが不一致");
        };
        let batch_max = apple
            .batch_max
            .map_or(if q.batch_refill { max } else { minimum }, |v| v.get());
        let target = remaining(apple, used).min(max).min(batch_max);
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
    let refill_need = if q.mirrored {
        let Some((bronze, cost)) = o
            .bronze_required
            .zip(q.ap_cost)
            .filter(|&(n, cost)| (1..=cost.div_ceil(10)).contains(&n))
        else {
            return Stop("赤銅の必要数不明");
        };
        let shortage = if let Some(ap) = o.ap {
            let Some(shortage) = cost.checked_sub(ap).filter(|ap| ap.div_ceil(10) == bronze) else {
                return Stop("不足APと赤銅の必要数が不一致");
            };
            shortage
        } else {
            // The displayed bronze quantity rounds the shortage up to multiples of ten AP.
            (bronze - 1) * 10 + 1
        };
        let cap = o.ap_cap.or(q.ap_cap);
        if cap.is_some_and(|n| !(cost..=999).contains(&n) || q.ap_cap.is_some_and(|c| c != n)) {
            return Stop("AP上限が不一致");
        }
        Some((bronze, shortage, cap, cost))
    } else {
        None
    };
    // A rounded bronze count can straddle the boundary between one and two
    // silver apples. Keep the uncertain dialog as a last resort on this page.
    let mut tentative = None;
    let mut short_budget = None;
    let mut short_stock = false;
    let mut short_batch = false;
    for a in q.apples.iter().filter(|a| remaining(a, used) > 0) {
        if let Some((bronze, shortage, cap, cost)) = refill_need {
            let required = match a.kind {
                Fruit::Bronze => bronze,
                Fruit::Silver => match cap.map(|cap| gain(Fruit::Silver, cap)) {
                    Some(0) => {
                        short_stock = true;
                        continue;
                    }
                    Some(gain) => shortage.div_ceil(gain),
                    None => 1,
                },
                Fruit::Blue => shortage.div_ceil(40),
                Fruit::Gold | Fruit::Quartz => {
                    if empty.contains(&a.kind) {
                        short_stock = true;
                        continue;
                    }
                    return tentative.unwrap_or(Act(Intent::RefillTop));
                }
            };
            let Some(&stock) = o.stock.get(&a.kind) else {
                if tentative.is_some() {
                    continue;
                }
                return Stop("りんご在庫不明");
            };
            let remaining = remaining(a, used);
            let batch_limit = a.batch_max.map_or(u32::MAX, |n| n.get());
            let available = stock.min(remaining).min(batch_limit);
            if required > available {
                // Offer a budget extension only when the stock covers the full
                // need, the row is identified, and the per-refill cap allows it.
                // Rounded or unknown AP can leave the exact silver need unclear.
                if stock < required {
                    short_stock = true;
                } else if batch_limit < required {
                    short_batch = true;
                } else if required > remaining
                    && o.items.contains_key(&a.kind)
                    && (a.kind == Fruit::Bronze || o.ap.is_some())
                    && (a.kind != Fruit::Silver || cap.is_some())
                {
                    short_budget.get_or_insert(a.kind);
                }
                continue;
            }
            if a.kind == Fruit::Silver
                && cap.is_none_or(|cap| {
                    o.ap.is_none()
                        && bronze
                            .saturating_mul(10)
                            .min(cost)
                            .div_ceil(gain(Fruit::Silver, cap))
                            > available
                })
                && o.items.contains_key(&a.kind)
            {
                tentative = Some(Act(Intent::Apple(a.kind)));
                continue;
            }
        }
        match o.stock.get(&a.kind) {
            Some(0) => continue,
            Some(_) if o.items.contains_key(&a.kind) => return Act(Intent::Apple(a.kind)),
            _ if tentative.is_some() => continue,
            _ => return Stop("りんご在庫・対象不明"),
        }
    }
    tentative.unwrap_or(Stop(match short_budget {
        Some(Fruit::Bronze) => "[AP_REMAINDER_BRONZE] 所持数は足りますが、赤銅リンゴの残り予算だけでは次の1周分を回復できません。",
        Some(Fruit::Blue) => "[AP_REMAINDER_BLUE] 所持数は足りますが、青銅リンゴの残り予算だけでは次の1周分を回復できません。",
        Some(Fruit::Silver) => "[AP_REMAINDER_SILVER] 所持数は足りますが、白銀リンゴの残り予算だけでは次の1周分を回復できません。",
        _ if short_stock => "[AP_STOCK_INSUFFICIENT] 設定した回復手段では所持数が足りません。",
        _ if short_batch => "[AP_BATCH_TOO_SMALL] 次の周回に必要な個数が、1回の回復上限を超えています。",
        _ => "AP不足・りんご上限",
    }))
}
