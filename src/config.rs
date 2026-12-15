use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Color {
    Arts,
    Buster,
    Quick,
}
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Hash)]
pub enum Chain {
    Arts,
    Buster,
    Quick,
    Mighty,
    Avoid,
}
pub type Priority = [Color; 3];
fn priority() -> Priority {
    [Color::Arts, Color::Buster, Color::Quick]
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Fruit {
    Bronze,
    Blue,
    Silver,
    Gold,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Apple {
    #[serde(rename = "type")]
    pub kind: Fruit,
    pub limit: u32,
    pub batch_max: Option<std::num::NonZeroU32>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupportRoute {
    pub label: String,
    #[serde(default)]
    pub repeat_only: bool,
    pub servant: Option<String>,
    pub party: Option<String>,
    pub actions: Option<Vec<Action>>,
    pub min_class_score: Option<u32>,
    pub min_grand_score: Option<u32>,
    #[serde(default)]
    pub require_bond_np50: bool,
    pub min_np_level: u32,
    pub min_level: u32,
    pub player_alias: Option<String>,
    pub mlb_ce: Option<String>,
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Support {
    #[serde(default)]
    pub routes: Vec<SupportRoute>,
    pub servant: Option<String>,
    pub min_level: Option<u32>,
    pub min_np_level: Option<u32>,
    pub min_class_score: Option<u32>,
    #[serde(default)]
    pub grand: bool,
    pub min_grand_score: Option<u32>,
    #[serde(default)]
    pub require_bond_np50: bool,
    pub reward_ce: Option<String>,
    pub reward_mlb: Option<bool>,
    pub ce: Option<String>,
    pub mlb: Option<bool>,
    #[serde(default)]
    pub min_skills: [Option<u8>; 3],
    #[serde(default)]
    pub friends_only: bool,
    #[serde(default = "refreshes")]
    pub max_refreshes: u32,
}
fn refreshes() -> u32 {
    3
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    pub max_turns: u32,
    pub card_priority: Option<Priority>,
}
#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Skill {
    pub servant: u8,
    pub slot: u8,
    pub target: Option<u8>,
}
#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MasterSkill {
    pub slot: u8,
    pub target: Option<u8>,
}
#[derive(Debug, Deserialize, Clone, PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
pub enum Action {
    Skill { skill: Skill },
    MasterSkill { master_skill: MasterSkill },
    EnemyTarget { enemy_target: u8 },
    Np { np: u8 },
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub wave: u8,
    pub card_priority: Option<Priority>,
    #[serde(default)]
    pub chain_priority: Vec<Chain>,
    pub actions: Vec<Action>,
    pub if_enemies_remain: Option<Follow>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runs {
    Count(u64),
    Unlimited,
}
impl<'de> Deserialize<'de> for Runs {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        match serde_yaml_ng::Value::deserialize(d)? {
            serde_yaml_ng::Value::String(s) if s == "unlimited" => Ok(Self::Unlimited),
            v => v
                .as_u64()
                .filter(|n| *n > 0)
                .map(Self::Count)
                .ok_or_else(|| serde::de::Error::custom("runs must be positive or unlimited")),
        }
    }
}
#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct LootPolicy {
    #[serde(default)]
    pub templates: std::collections::BTreeMap<String, Vec<std::num::NonZeroU32>>,
    #[serde(default)]
    pub stop_at: std::collections::BTreeMap<String, std::num::NonZeroU32>,
    #[serde(default)]
    pub save_png: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quest {
    pub version: u8,
    pub quest: String,
    pub party: String,
    pub runs: Runs,
    #[serde(default)]
    pub mirrored: bool,
    #[serde(default)]
    pub confirm_departure: bool,
    #[serde(default)]
    pub apples: Vec<Apple>,
    #[serde(default)]
    pub ap_cost: Option<u32>,
    pub ap_cap: Option<u32>,
    #[serde(default)]
    pub batch_refill: bool,
    pub support: Support,
    pub loot: Option<LootPolicy>,
    #[serde(default = "priority")]
    pub card_priority: Priority,
    pub turns: Vec<Turn>,
}
fn colors(p: Priority) -> bool {
    p.into_iter().collect::<HashSet<_>>().len() == 3
}
pub fn parse(text: &str) -> Result<Quest> {
    let q = parse_for_inspect(text)?;
    ensure!(!q.turns.is_empty(), "turns: [] は inspect 専用です");
    Ok(q)
}

pub(crate) fn parse_for_inspect(text: &str) -> Result<Quest> {
    // Reject duplicate mapping keys before untagged actions can discard them.
    let _: serde_yaml_ng::Value = serde_yaml_ng::from_str(text)?;
    let q: Quest = serde_yaml_ng::from_str(text).context("quest YAML")?;
    ensure!(
        q.version == 1 && !q.quest.trim().is_empty() && !q.party.trim().is_empty(),
        "version/quest/party"
    );
    ensure!(
        q.apples
            .iter()
            .map(|a| a.kind)
            .collect::<HashSet<_>>()
            .len()
            == q.apples.len(),
        "duplicate apples"
    );
    let mirrored_recovery = q.mirrored && q.apples.iter().any(|a| a.limit > 0);
    ensure!(
        q.ap_cap.is_none_or(|cap| (1..=999).contains(&cap))
            && (!mirrored_recovery
                || q.ap_cost
                    .is_some_and(|cost| (1..=q.recovery_ap_cap()).contains(&cost))),
        "ap_cost must be positive and at most ap_cap for mirrored recovery"
    );
    ensure!(
        !(q.batch_refill || q.apples.iter().any(|a| a.batch_max.is_some()))
            || (mirrored_recovery
                && q.apples
                    .iter()
                    .any(|a| { a.limit > 0 && matches!(a.kind, Fruit::Bronze | Fruit::Silver) })),
        "batch recovery requires mirrored bronze or silver"
    );
    if let Some(loot) = &q.loot {
        ensure!(
            (loot.save_png || !loot.templates.is_empty())
                && loot
                    .stop_at
                    .keys()
                    .all(|key| loot.templates.contains_key(key))
                && loot.templates.iter().all(|(key, quantities)| {
                    !key.is_empty()
                        && key
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                        && !quantities.is_empty()
                        && quantities.iter().collect::<HashSet<_>>().len() == quantities.len()
                }),
            "loot の手本・数量・停止条件が不正です"
        );
    }
    ensure!(colors(q.card_priority), "card_priority");
    ensure!(
        q.support
            .min_skills
            .iter()
            .flatten()
            .all(|x| (1..=10).contains(x)),
        "support.min_skills"
    );
    ensure!(
        q.support.mlb.is_none() || q.support.ce.is_some(),
        "mlb requires ce"
    );
    let s = &q.support;
    ensure!(
        s.min_level.is_none_or(|v| (1..=120).contains(&v)),
        "support.min_level"
    );
    ensure!(
        s.min_np_level.is_none_or(|v| (1..=5).contains(&v)),
        "support.min_np_level"
    );
    ensure!(
        s.min_class_score.is_none_or(|v| v <= 62),
        "support.min_class_score"
    );
    ensure!(
        s.min_grand_score.is_none_or(|v| v <= 16),
        "support.min_grand_score"
    );
    ensure!(
        s.grand || (s.min_grand_score.is_none() && !s.require_bond_np50 && s.reward_ce.is_none()),
        "min_grand_score / require_bond_np50 / reward_ce requires grand: true"
    );
    ensure!(
        s.reward_mlb.is_none() || s.reward_ce.is_some(),
        "reward_mlb requires reward_ce"
    );
    if !s.routes.is_empty() {
        let multi = s.servant.is_none()
            && s.routes
                .iter()
                .all(|r| r.servant.as_ref().is_some_and(|v| !v.trim().is_empty()));
        ensure!(
            s.friends_only
                && q.mirrored
                && ((q.confirm_departure && matches!(q.runs, Runs::Count(_)))
                    || (multi
                        && s.grand
                        && !q.confirm_departure
                        && matches!(q.runs, Runs::Unlimited))),
            "自動分岐は冠位フレンド限定で全分岐にサーヴァントを指定してください"
        );
        ensure!(
            multi || (s.servant.is_some() && s.routes.iter().all(|r| r.servant.is_none())),
            "共通のサーヴァントと分岐別のサーヴァントは混在できません"
        );
        ensure!(
            s.ce.is_none() && s.mlb.is_none(),
            "routes と共通礼装条件は併用できません"
        );
        let mut ces = HashSet::new();
        for route in &s.routes {
            ensure!(
                !route.label.trim().is_empty()
                    && (1..=5).contains(&route.min_np_level)
                    && (1..=120).contains(&route.min_level)
                    && route
                        .player_alias
                        .as_ref()
                        .is_none_or(|a| !a.trim().is_empty()),
                "support.routes"
            );
            ensure!(
                route.min_class_score.is_none_or(|n| n <= 62)
                    && route.min_grand_score.is_none_or(|n| s.grand && n <= 16)
                    && (!route.require_bond_np50 || s.grand),
                "分岐のスコア・絆NP条件が不正です"
            );
            if multi {
                ensure!(
                    !q.turns.is_empty()
                        && route.party.as_ref().is_some_and(|p| !p.trim().is_empty())
                        && route.actions.as_ref().is_some_and(|a| !a.is_empty()),
                    "分岐ごとの編成・戦闘手順が必要です"
                );
            } else {
                ensure!(
                    route.party.is_none() && route.actions.is_none() && !route.repeat_only,
                    "分岐の戦闘手順にはサーヴァント指定が必要です"
                );
            }
            if let Some(ce) = &route.mlb_ce {
                ces.insert(ce);
                ensure!(
                    !ce.trim().is_empty() && ces.len() == 1,
                    "分岐で照合できる礼装は1種です"
                );
            }
        }
    }
    let mut wave = 0;
    for (i, t) in q.turns.iter().enumerate() {
        ensure!(
            t.wave > 0 && t.wave >= wave && t.wave - wave <= 1,
            "turns[{i}].wave"
        );
        wave = t.wave;
        ensure!(
            t.card_priority.is_none_or(colors),
            "turns[{i}].card_priority"
        );
        ensure!(
            t.chain_priority.iter().collect::<HashSet<_>>().len() == t.chain_priority.len()
                && (t.chain_priority.is_empty()
                    || !t.actions.iter().any(|a| matches!(a, Action::Np { .. }))),
            "turns[{i}].chain_priority は重複なし・通常カードのみ対応"
        );
        if let Some(f) = &t.if_enemies_remain {
            ensure!(
                f.max_turns > 0
                    && f.card_priority.is_none_or(colors)
                    && q.turns.get(i + 1).is_none_or(|n| n.wave != wave),
                "turns[{i}].if_enemies_remain"
            );
        }
        validate_actions(&t.actions, i)?;
    }
    for (i, route) in s.routes.iter().enumerate() {
        if let Some(actions) = &route.actions {
            ensure!(
                q.turns.first().is_none_or(|t| t.chain_priority.is_empty())
                    || !actions.iter().any(|a| matches!(a, Action::Np { .. })),
                "routes[{i}] の宝具と初手の chain_priority は併用できません"
            );
            validate_actions(actions, i)?;
        }
    }
    Ok(q)
}

fn validate_actions(actions: &[Action], i: usize) -> Result<()> {
    let mut nps = HashSet::new();
    for (j, act) in actions.iter().enumerate() {
        let valid = |n: u8| (1..=3).contains(&n);
        ensure!(
            match act {
                Action::Skill { skill: s } =>
                    nps.is_empty()
                        && valid(s.servant)
                        && valid(s.slot)
                        && s.target.is_none_or(valid),
                Action::MasterSkill { master_skill: m } =>
                    nps.is_empty() && valid(m.slot) && m.target.is_none_or(valid),
                Action::EnemyTarget { enemy_target } =>
                    nps.is_empty() && (1..=6).contains(enemy_target),
                Action::Np { np } => valid(*np) && nps.insert(*np),
            },
            "turns[{i}].actions[{j}]"
        );
    }
    Ok(())
}

impl Quest {
    pub fn recovery_ap_cap(&self) -> u32 {
        self.ap_cap.unwrap_or(142)
    }

    pub fn battle_variant(&self, index: usize) -> Option<Self> {
        let route = self.support.routes.get(index)?;
        let mut q = self.clone();
        q.party = route.party.clone()?;
        q.turns.first_mut()?.actions = route.actions.clone()?;
        q.support.servant = route.servant.clone();
        q.support.routes.clear();
        // AP and support recognition always use the parent catalog.
        q.apples.clear();
        q.loot = None;
        q.batch_refill = false;
        Some(q)
    }
}
