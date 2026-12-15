//! Replay independently observed confirmations. This executable has no device or live ledger.
use anyhow::{Result, bail, ensure};
use clap::Parser;
use serde::Deserialize;
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Parser)]
#[command(about = "周回外の操作条件と上限を保存した観測値で検証します。実機入力は行いません")]
struct Args {
    yaml: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Review {
    policy: Policy,
    observations: Vec<Pair>,
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
enum Policy {
    FriendPoints {
        pool: String,
        max_draws: u32,
        max_points: u32,
    },
    Lottery {
        event: String,
        first_box: u32,
        max_boxes: u32,
        max_draws: u32,
        max_currency: u32,
    },
    Gifts {
        item: String,
        max_stack: u32,
        max_total: u32,
    },
    Enhance {
        target: Target,
        goal: u32,
        max_qp: u32,
        materials: BTreeMap<String, u32>,
    },
}

#[derive(Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Target {
    Servant { id: String },
    Skill { id: String, slot: u8 },
    CraftEssence { id: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    receipt: String,
    before: Screen,
    recheck: Screen,
    confirmed: bool,
}

#[derive(Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Material {
    item: String,
    quantity: u32,
    stock: u32,
    protected: bool,
    equipped: bool,
}

#[derive(Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "screen", rename_all = "snake_case", deny_unknown_fields)]
enum Screen {
    FriendPoints {
        pool: String,
        draws: u32,
        points: u32,
        cost: u32,
        free_slots: u32,
    },
    Lottery {
        event: String,
        box_number: u32,
        draws: u32,
        currency: u32,
        cost: u32,
        gift_slots: u32,
    },
    Reset {
        event: String,
        box_number: u32,
        remaining: u32,
        reset_available: bool,
    },
    Gift {
        row: String,
        item: String,
        quantity: u32,
        free_slots: u32,
    },
    Enhance {
        target: Target,
        current: u32,
        after: u32,
        level_cap: u32,
        qp: u32,
        cost: u32,
        selected: Vec<Material>,
    },
    Unknown,
}

#[derive(Default)]
struct Usage {
    count: u32,
    spent: u32,
    resets: u32,
    level: Option<u32>,
    materials: BTreeMap<String, u32>,
}

fn debit(total: &mut u32, amount: u32, limit: u32) -> Result<()> {
    ensure!(
        amount > 0 && amount <= limit.saturating_sub(*total),
        "数量または累積上限"
    );
    *total += amount;
    Ok(())
}

impl Policy {
    fn review(&self, screen: &Screen, state: &mut Usage) -> Result<()> {
        match (self, screen) {
            (
                Self::FriendPoints {
                    pool,
                    max_draws,
                    max_points,
                },
                Screen::FriendPoints {
                    pool: shown,
                    draws,
                    points,
                    cost,
                    free_slots,
                },
            ) => {
                ensure!(
                    !pool.trim().is_empty()
                        && pool == shown
                        && cost <= points
                        && draws <= free_slots,
                    "召喚先・残高・空き枠"
                );
                debit(&mut state.count, *draws, *max_draws)?;
                debit(&mut state.spent, *cost, *max_points)?;
            }
            (
                Self::Lottery {
                    event,
                    first_box,
                    max_boxes,
                    max_draws,
                    max_currency,
                },
                Screen::Lottery {
                    event: shown,
                    box_number,
                    draws,
                    currency,
                    cost,
                    gift_slots,
                },
            ) => {
                ensure!(
                    !event.trim().is_empty()
                        && shown == event
                        && *first_box > 0
                        && state.resets < *max_boxes
                        && first_box.checked_add(state.resets) == Some(*box_number),
                    "イベントまたは箱番号"
                );
                ensure!(
                    cost <= currency && draws <= gift_slots,
                    "通貨またはプレゼント枠"
                );
                debit(&mut state.count, *draws, *max_draws)?;
                debit(&mut state.spent, *cost, *max_currency)?;
            }
            (
                Self::Lottery {
                    event,
                    first_box,
                    max_boxes,
                    max_draws,
                    max_currency,
                },
                Screen::Reset {
                    event: shown,
                    box_number,
                    remaining: 0,
                    reset_available: true,
                },
            ) => {
                ensure!(
                    !event.trim().is_empty()
                        && shown == event
                        && *first_box > 0
                        && first_box.checked_add(state.resets) == Some(*box_number)
                        && *box_number < u32::MAX
                        && state.count < *max_draws
                        && state.spent < *max_currency,
                    "箱切替条件"
                );
                debit(&mut state.resets, 1, max_boxes.saturating_sub(1))?;
            }
            (
                Self::Gifts {
                    item,
                    max_stack,
                    max_total,
                },
                Screen::Gift {
                    row,
                    item: shown,
                    quantity,
                    free_slots,
                },
            ) => {
                ensure!(
                    !row.trim().is_empty()
                        && !item.trim().is_empty()
                        && item == shown
                        && quantity <= max_stack
                        && quantity <= free_slots,
                    "受取対象・個数・空き枠"
                );
                debit(&mut state.count, *quantity, *max_total)?;
            }
            (
                Self::Enhance {
                    target,
                    goal,
                    max_qp,
                    materials,
                },
                Screen::Enhance {
                    target: shown,
                    current,
                    after,
                    level_cap,
                    qp,
                    cost,
                    selected,
                },
            ) => {
                ensure!(
                    target == shown
                        && *current > 0
                        && current < after
                        && after <= goal
                        && after <= level_cap
                        && state.level.is_none_or(|last| last == *current),
                    "強化対象またはレベル"
                );
                let id = match target {
                    Target::Skill { id, slot } => {
                        ensure!(
                            (1..=3).contains(slot) && *goal <= 10 && *after == current + 1,
                            "スキル枠またはレベル"
                        );
                        id
                    }
                    Target::Servant { id } | Target::CraftEssence { id } => id,
                };
                ensure!(
                    !id.trim().is_empty() && cost <= qp && !selected.is_empty(),
                    "対象・QP・素材"
                );
                debit(&mut state.spent, *cost, *max_qp)?;
                let mut seen = std::collections::BTreeSet::new();
                for m in selected {
                    ensure!(
                        !m.item.trim().is_empty()
                            && m.item != *id
                            && seen.insert(&m.item)
                            && !m.protected
                            && !m.equipped
                            && m.quantity <= m.stock,
                        "素材の保護・重複・装備・在庫"
                    );
                    debit(
                        state.materials.entry(m.item.clone()).or_default(),
                        m.quantity,
                        materials.get(&m.item).copied().unwrap_or(0),
                    )?;
                }
                state.level = Some(*after);
            }
            _ => bail!("画面不明または許可されていない操作"),
        }
        Ok(())
    }
}

fn replay(review: &Review) -> Result<Usage> {
    let mut state = Usage::default();
    let mut receipts = BTreeMap::new();
    ensure!(!review.observations.is_empty(), "観測なし");
    for pair in &review.observations {
        ensure!(
            !pair.receipt.trim().is_empty() && pair.before == pair.recheck,
            "記録ID欠落または再確認不一致"
        );
        if let Some(old) = receipts.get(&pair.receipt) {
            ensure!(*old == &pair.before && pair.confirmed, "記録IDの競合");
            continue;
        }
        review.policy.review(&pair.before, &mut state)?;
        ensure!(pair.confirmed, "結果未確認。再送を保留");
        receipts.insert(&pair.receipt, &pair.before);
    }
    Ok(state)
}

fn main() -> Result<()> {
    let data = fs::read(Args::parse().yaml)?;
    let _: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&data)?;
    let result = replay(&serde_yaml_ng::from_slice(&data)?)?;
    println!(
        "オフライン照合済み  抽選・受取数 {}  消費 {}  箱切替 {}  到達レベル {:?}  素材 {:?}",
        result.count, result.spent, result.resets, result.level, result.materials
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(policy: &str, screen: &str) -> Result<Usage> {
        let yaml = format!(
            "policy: {{{policy}}}\nobservations:\n  - receipt: one\n    before: &s {{{screen}}}\n    recheck: *s\n    confirmed: true"
        );
        replay(&serde_yaml_ng::from_str(&yaml).unwrap())
    }

    #[test]
    fn replay_rejects_conflicting_receipts_and_unconfirmed_spend() {
        let yaml = include_str!("../../examples/review-actions.yaml");
        let parse = |s: &str| serde_yaml_ng::from_str::<Review>(s).unwrap();
        let duplicate =
            format!("{yaml}  - {{receipt: fp-1, before: *fp, recheck: *fp, confirmed: true}}");
        assert_eq!(replay(&parse(&duplicate)).unwrap().spent, 2000);
        assert!(
            replay(&parse(
                &duplicate.replace("receipt: fp-1,", "receipt: fp-2,")
            ))
            .is_err()
        );
        for change in [
            yaml.replace("confirmed: true", "confirmed: false"),
            yaml.replace("points: 3000", "points: 1999"),
            yaml.replace("free_slots: 10", "free_slots: 9"),
            yaml.replace("recheck: *fp", "recheck: {screen: unknown}"),
            yaml.replace("pool: regular\n", "pool: limited\n"),
        ] {
            assert!(replay(&parse(&change)).is_err());
        }
    }

    #[test]
    fn lottery_requires_empty_box_and_budget_for_the_next_box() {
        let policy = "mode: lottery, event: winter, first_box: 1, max_boxes: 2, max_draws: 20, max_currency: 40";
        let reset =
            "screen: reset, event: winter, box_number: 1, remaining: 0, reset_available: true";
        assert_eq!(check(policy, reset).unwrap().resets, 1);
        assert!(check(policy, &reset.replace("remaining: 0", "remaining: 1")).is_err());
        assert!(check(&policy.replace("max_boxes: 2", "max_boxes: 1"), reset).is_err());
        let draw = "screen: lottery, event: winter, box_number: 1, draws: 10, currency: 20, cost: 20, gift_slots: 10";
        assert_eq!(check(policy, draw).unwrap().count, 10);
        assert!(check(policy, &draw.replace("currency: 20", "currency: 19")).is_err());
        assert!(check(policy, &draw.replace("gift_slots: 10", "gift_slots: 0")).is_err());
    }

    #[test]
    fn gift_filters_by_item_stack_and_space() {
        let p = "mode: gifts, item: ember, max_stack: 5, max_total: 10";
        let s = "screen: gift, row: row1, item: ember, quantity: 5, free_slots: 7";
        assert_eq!(check(p, s).unwrap().count, 5);
        for bad in [
            s.replace("ember", "other"),
            s.replace("quantity: 5", "quantity: 6"),
            s.replace("slots: 7", "slots: 4"),
        ] {
            assert!(check(p, &bad).is_err());
        }
    }

    #[test]
    fn enhancements_check_identity_and_resources() {
        for target in [
            "kind: servant, id: a",
            "kind: craft_essence, id: a",
            "kind: skill, id: a, slot: 2",
        ] {
            let p = format!(
                "mode: enhance, target: {{{target}}}, goal: 10, max_qp: 100, materials: {{x: 2}}"
            );
            let s = format!(
                "screen: enhance, target: {{{target}}}, current: 8, after: 9, level_cap: 10, qp: 100, cost: 90, selected: [{{item: x, quantity: 2, stock: 2, protected: false, equipped: false}}]"
            );
            assert_eq!(check(&p, &s).unwrap().level, Some(9));
            for bad in [
                s.replace("id: a", "id: b"),
                s.replace("protected: false", "protected: true"),
                s.replace("equipped: false", "equipped: true"),
                s.replace("item: x", "item: y"),
                s.replace("qp: 100", "qp: 20"),
                s.replace("after: 9", "after: 11"),
            ] {
                assert!(check(&p, &bad).is_err());
            }
            if target.contains("skill") {
                assert!(check(&p, &s.replace("slot: 2", "slot: 3")).is_err());
            }
        }
    }
}
