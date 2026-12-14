use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Color {
    Arts,
    Buster,
    Quick,
}
pub type Priority = [Color; 3];
fn priority() -> Priority {
    [Color::Arts, Color::Buster, Color::Quick]
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fruit {
    Bronze,
    Blue,
    Silver,
    Gold,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Apple {
    #[serde(rename = "type")]
    pub kind: Fruit,
    pub limit: u32,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Support {
    pub servant: Option<String>,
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
#[derive(Debug, Deserialize)]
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
#[serde(untagged, deny_unknown_fields)]
pub enum Action {
    Skill { skill: Skill },
    Np { np: u8 },
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub wave: u8,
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
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quest {
    pub version: u8,
    pub quest: String,
    pub party: String,
    pub runs: Runs,
    #[serde(default)]
    pub apples: Vec<Apple>,
    pub support: Support,
    #[serde(default = "priority")]
    pub card_priority: Priority,
    pub turns: Vec<Turn>,
}
fn colors(p: Priority) -> bool {
    p.into_iter().collect::<HashSet<_>>().len() == 3
}
pub fn parse(text: &str) -> Result<Quest> {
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
    ensure!(!q.turns.is_empty(), "empty turns");
    let mut wave = 0;
    for (i, t) in q.turns.iter().enumerate() {
        ensure!(
            t.wave > 0 && t.wave >= wave && t.wave - wave <= 1,
            "turns[{i}].wave"
        );
        wave = t.wave;
        if let Some(f) = &t.if_enemies_remain {
            ensure!(
                f.max_turns > 0
                    && f.card_priority.is_none_or(colors)
                    && q.turns.get(i + 1).is_none_or(|n| n.wave != wave),
                "turns[{i}].if_enemies_remain"
            );
        }
        let mut nps = HashSet::new();
        for (j, act) in t.actions.iter().enumerate() {
            let valid = |n: u8| (1..=3).contains(&n);
            ensure!(
                match act {
                    Action::Skill { skill: s } =>
                        nps.is_empty()
                            && valid(s.servant)
                            && valid(s.slot)
                            && s.target.is_none_or(valid),
                    Action::Np { np } => valid(*np) && nps.insert(*np),
                },
                "turns[{i}].actions[{j}]"
            );
        }
    }
    Ok(q)
}
