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
        if used.selection == Some(kind)
            && o.quantity == Some(1)
            && o.confirm_at.is_some()
            && q.apples.iter().any(|a| a.kind == kind && available(a))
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
        match o.stock.get(&a.kind) {
            Some(0) => continue,
            Some(_) if o.items.contains_key(&a.kind) => return Act(Intent::Apple(a.kind)),
            _ => return Stop("りんご在庫・対象不明"),
        }
    }
    Stop("AP不足・りんご上限")
}
