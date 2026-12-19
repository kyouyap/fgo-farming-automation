use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum GameServer {
    #[default]
    Jp,
    Cn,
    Tw,
    En,
    Kr,
}

impl GameServer {
    pub fn code(self) -> &'static str {
        match self {
            Self::Jp => "jp",
            Self::Cn => "cn",
            Self::Tw => "tw",
            Self::En => "en",
            Self::Kr => "kr",
        }
    }
    pub(crate) fn local_language(self) -> bool {
        matches!(self, Self::En | Self::Kr)
    }
    pub(crate) fn localized(self, folder: &std::path::Path, name: &str) -> std::path::PathBuf {
        if self.local_language() {
            // Flat files are part of the party template digest and session copy.
            let leaf = name.rsplit('/').next().unwrap_or(name);
            folder.join(format!("server-{}-{leaf}", self.code()))
        } else {
            self.templates().join(name)
        }
    }
    pub fn templates(self) -> std::path::PathBuf {
        if self.local_language() {
            return self
                .registration(std::path::Path::new(".local"))
                .join("templates");
        }
        std::path::Path::new(".local/upstream/mash/src-tauri/resources/servers")
            .join(self.code())
            .join("templates")
    }
    pub fn support_anchor(self) -> std::path::PathBuf {
        self.localized(
            &self.templates(),
            "screen_support/button_support_form_confirm.png",
        )
    }
    pub(crate) fn registration(self, root: &std::path::Path) -> std::path::PathBuf {
        if self == Self::Jp {
            root.to_owned()
        } else {
            root.join("servers").join(self.code())
        }
    }
}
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
    Brave,
    Avoid,
}
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BraveChain {
    #[default]
    None,
    WithNp,
    Always,
    Avoid,
}

impl BraveChain {
    pub(crate) fn for_np_count(self, count: usize) -> Self {
        match (self, count) {
            (Self::WithNp, 0) | (_, 2..) => Self::None,
            _ => self,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CardOrder {
    #[default]
    Native,
    Fga,
}

impl CardOrder {
    pub(crate) fn fga_without_chains(self, enabled: bool) -> bool {
        self == Self::Fga && !enabled
    }
}

pub(crate) struct CardPolicy<'a> {
    pub priority: Priority,
    pub chains: &'a [Chain],
    pub fga_without_chains: bool,
    pub avoid_order_by_owner: bool,
    pub rearrange: bool,
    pub brave: BraveChain,
    pub servants: Option<&'a [ServantTarget]>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Hash)]
#[serde(untagged, deny_unknown_fields)]
pub enum ServantTarget {
    Front(u8),
    Named { actor: String },
}

fn read_servant_priority<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<Vec<ServantTarget>>, D::Error> {
    Vec::deserialize(deserializer).map(Some)
}

fn validate_servant_priority(list: Option<&[ServantTarget]>, mirrored: bool) -> Result<()> {
    let list = list.unwrap_or_default();
    ensure!(
        list.is_empty() || (mirrored && list.len() <= 6),
        "servant_priority: ミラーリングで6件以内を指定してください"
    );
    let mut seen = HashSet::new();
    ensure!(
        list.iter().all(|target| seen.insert(target)
            && match target {
                ServantTarget::Front(slot) => (1..=3).contains(slot),
                ServantTarget::Named { actor } => valid_actor_id(actor),
            }),
        "servant_priority: 枠番号1〜3または有効な actor を重複なく指定してください"
    );
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum Affinity {
    Weak,
    Normal,
    Resist,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
pub enum CardScore {
    WB,
    WA,
    WQ,
    B,
    A,
    Q,
    RB,
    RA,
    RQ,
}

impl CardScore {
    fn from_card(color: Color, affinity: Affinity) -> Self {
        use Affinity::*;
        use Color::*;
        match (color, affinity) {
            (Buster, Weak) => Self::WB,
            (Arts, Weak) => Self::WA,
            (Quick, Weak) => Self::WQ,
            (Buster, Normal) => Self::B,
            (Arts, Normal) => Self::A,
            (Quick, Normal) => Self::Q,
            (Buster, Resist) => Self::RB,
            (Arts, Resist) => Self::RA,
            (Quick, Resist) => Self::RQ,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Priority {
    Colors([Color; 3]),
    Affinities([CardScore; 9]),
}

impl Priority {
    fn valid(self) -> bool {
        match self {
            Self::Colors(colors) => colors.into_iter().collect::<HashSet<_>>().len() == 3,
            Self::Affinities(scores) => scores.into_iter().collect::<HashSet<_>>().len() == 9,
        }
    }

    pub(crate) fn uses_affinity(self) -> bool {
        matches!(self, Self::Affinities(_))
    }

    pub(crate) fn rank(self, color: Color, affinity: Option<Affinity>) -> Option<usize> {
        match self {
            Self::Colors(colors) => colors.iter().position(|&c| c == color),
            Self::Affinities(scores) => {
                let score = CardScore::from_card(color, affinity?);
                scores.iter().position(|&s| s == score)
            }
        }
    }
}

fn parse_fga_priority(input: &str) -> Result<Vec<Priority>> {
    let raw = if input.trim().is_empty() {
        "WB, WA, WQ, B, A, Q, RB, RA, RQ"
    } else {
        input
    };
    raw.lines()
        .enumerate()
        .map(|(index, line)| {
            let parse = || -> Result<Priority> {
                let values = line
                    .split(',')
                    .map(|token| {
                        use CardScore::*;
                        Ok(match token.trim().to_ascii_uppercase().as_str() {
                            "WB" => WB,
                            "WA" => WA,
                            "WQ" => WQ,
                            "B" | "XB" => B,
                            "A" | "XA" => A,
                            "Q" | "XQ" => Q,
                            "RB" => RB,
                            "RA" => RA,
                            "RQ" => RQ,
                            _ => anyhow::bail!("不明な色または相性です"),
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                let priority = Priority::Affinities(
                    values
                        .try_into()
                        .map_err(|_| anyhow::anyhow!("9種類を指定してください"))?,
                );
                ensure!(priority.valid(), "色と相性の組が重複しています");
                Ok(priority)
            };
            parse().with_context(|| format!("fga_card_priority: Wave {}", index + 1))
        })
        .collect()
}

fn priority() -> Priority {
    Priority::Colors([Color::Arts, Color::Buster, Color::Quick])
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Fruit {
    Bronze,
    Blue,
    Silver,
    Gold,
    Quartz,
}
impl Fruit {
    pub(crate) fn upper(self) -> bool {
        matches!(self, Self::Gold | Self::Quartz)
    }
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
pub struct PreferredCe {
    pub ce: String,
    #[serde(default)]
    pub mlb: bool,
}

fn validate_preferred_ces(candidates: &[PreferredCe], both: bool, grand: bool) -> Result<()> {
    let mut seen = HashSet::new();
    ensure!(
        candidates
            .iter()
            .all(|candidate| !candidate.ce.trim().is_empty() && seen.insert(&candidate.ce)),
        "preferred_ces に空の礼装名または重複があります"
    );
    ensure!(
        !both || (grand && !candidates.is_empty()),
        "require_both_normal_and_reward_match requires grand: true and preferred_ces"
    );
    Ok(())
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BondCeEffect {
    Normal,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupportRoute {
    pub label: String,
    #[serde(default)]
    pub repeat_only: bool,
    pub servant: Option<String>,
    pub party: Option<String>,
    pub party_selection: Option<u8>,
    pub actions: Option<Vec<Action>>,
    pub min_class_score: Option<u32>,
    pub min_grand_score: Option<u32>,
    #[serde(default)]
    pub require_bond_np50: bool,
    pub bond_ce_effect: Option<BondCeEffect>,
    pub min_np_level: u32,
    pub min_level: u32,
    pub player_alias: Option<String>,
    pub mlb_ce: Option<String>,
    #[serde(default)]
    pub preferred_ces: Vec<PreferredCe>,
    #[serde(default)]
    pub require_both_normal_and_reward_match: bool,
}
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SupportMode {
    #[default]
    Preferred,
    First,
    Manual,
}
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SupportFallback {
    First,
    Manual,
}
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SupportClass {
    All,
    Saber,
    Archer,
    Lancer,
    Rider,
    Caster,
    Assassin,
    Berserker,
    Extra,
    Mix,
}
impl SupportClass {
    pub(crate) fn index(self) -> usize {
        match self {
            Self::All => 0,
            Self::Saber => 1,
            Self::Archer => 2,
            Self::Lancer => 3,
            Self::Rider => 4,
            Self::Caster => 5,
            Self::Assassin => 6,
            Self::Berserker => 7,
            Self::Extra => 8,
            Self::Mix => 9,
        }
    }
    pub(crate) fn mark(self, enabled: bool) -> String {
        format!(
            "class-tabs/tab-{}-{}",
            format!("{self:?}").to_ascii_lowercase(),
            if enabled { "on" } else { "off" }
        )
    }
    // Centers of the ten JP header diamonds in the 1920×1080 viewport.
    pub(crate) fn center(self) -> [usize; 2] {
        [139 + 101 * self.index(), 192]
    }
}
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FgaPreferredSupport {
    pub servants: Vec<String>,
    pub friend_names: Vec<String>,
    pub equipped_ces: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Support {
    pub class_tab: Option<SupportClass>,
    #[serde(default)]
    pub also_check_all: bool,
    pub swipes_per_update: Option<u32>,
    #[serde(default)]
    pub mode: SupportMode,
    pub fga_preferred: Option<FgaPreferredSupport>,
    #[serde(default)]
    pub images: BTreeMap<crate::native_vision::support::CropKind, String>,
    pub fallback: Option<SupportFallback>,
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
    pub bond_ce_effect: Option<BondCeEffect>,
    #[serde(default)]
    pub preferred_ces: Vec<PreferredCe>,
    #[serde(default)]
    pub require_both_normal_and_reward_match: bool,
    pub reward_ce: Option<String>,
    pub reward_mlb: Option<bool>,
    pub ce: Option<String>,
    pub mlb: Option<bool>,
    #[serde(default)]
    pub min_skills: [Option<u8>; 3],
    #[serde(default)]
    pub friends_only: bool,
    #[serde(default)]
    pub max_ascended: bool,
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
    pub rearrange_cards: Option<bool>,
    pub brave_chain: Option<BraveChain>,
    #[serde(default, deserialize_with = "read_servant_priority")]
    pub servant_priority: Option<Vec<ServantTarget>>,
    pub chain_priority: Option<Vec<Chain>>,
    #[serde(default)]
    pub auto_casts: AutoCasts,
}
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WaveCards {
    pub card_priority: Option<Priority>,
    pub rearrange_cards: Option<bool>,
    pub brave_chain: Option<BraveChain>,
    #[serde(default, deserialize_with = "read_servant_priority")]
    pub servant_priority: Option<Vec<ServantTarget>>,
    #[serde(default)]
    pub chain_priority: Vec<Chain>,
    /// Android can select its chain algorithm even with every chain entry disabled.
    pub fga_chain_priority_enabled: Option<bool>,
}
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Skill {
    pub servant: u8,
    pub slot: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<u8>,
}
impl Skill {
    pub(crate) fn key(&self) -> u8 {
        (self.servant - 1) * 3 + self.slot
    }

    fn valid(&self) -> bool {
        let front = |n| (1..=3).contains(&n);
        front(self.servant) && front(self.slot) && self.target.is_none_or(front)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ChoiceSkill {
    pub servant: u8,
    pub slot: u8,
    pub choices: Vec<SkillChoice>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub transform: bool,
}

impl ChoiceSkill {
    pub(crate) fn key(&self) -> u8 {
        (self.servant - 1) * 3 + self.slot
    }

    fn validate(&self, dialogs: &BTreeMap<String, SkillChoiceDialog>) -> Result<()> {
        ensure!(
            (1..=3).contains(&self.servant)
                && (1..=3).contains(&self.slot)
                && !self.choices.is_empty(),
            "skill_choice: 前衛・スキル枠は1〜3、choices は1件以上です"
        );
        let mut seen = HashSet::new();
        for choice in &self.choices {
            let id = choice.dialog();
            ensure!(
                seen.insert(id),
                "同じスキルにダイアログ {id} が重複しています"
            );
            let layout = dialogs
                .get(id)
                .with_context(|| format!("skill_choice_dialogs に {id} を登録してください"))?;
            ensure!(
                layout.accepts(choice),
                "ダイアログ {id} の対象枠または選択肢が不一致です"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
pub enum SkillChoice {
    Option {
        dialog: String,
        option: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        option_count: Option<u8>,
    },
    Target {
        dialog: String,
        target: u8,
    },
    Side {
        dialog: String,
        side: AllySide,
    },
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AllySide {
    Left,
    Right,
}

impl AllySide {
    pub(crate) fn button(self) -> u8 {
        match self {
            Self::Left => 1,
            Self::Right => 2,
        }
    }
}

pub(crate) const SOLO_ALLY_DIALOG: &str = "single-target-one";
pub(crate) const TWO_ALLY_DIALOG: &str = "single-target-two";

impl SkillChoice {
    pub(crate) fn dialog(&self) -> &str {
        match self {
            Self::Option { dialog, .. }
            | Self::Target { dialog, .. }
            | Self::Side { dialog, .. } => dialog,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum SkillChoiceDialog {
    Options {
        title: [usize; 4],
        options: Vec<[usize; 4]>,
    },
    Targets {
        title: [usize; 4],
        targets: BTreeMap<u8, [usize; 4]>,
    },
    TwoTargets {
        title: [usize; 4],
        two_targets: [[usize; 4]; 2],
    },
}

impl SkillChoiceDialog {
    pub(crate) fn title(&self) -> [usize; 4] {
        match self {
            Self::Options { title, .. }
            | Self::Targets { title, .. }
            | Self::TwoTargets { title, .. } => *title,
        }
    }

    pub(crate) fn buttons(&self) -> Vec<(u8, [usize; 4])> {
        match self {
            Self::Options { options, .. } => (1..).zip(options.iter().copied()).collect(),
            Self::Targets { targets, .. } => {
                targets.iter().map(|(&slot, &rect)| (slot, rect)).collect()
            }
            Self::TwoTargets { two_targets, .. } => {
                (1..).zip(two_targets.iter().copied()).collect()
            }
        }
    }

    fn accepts(&self, step: &SkillChoice) -> bool {
        // Only a verified numeric target can resolve to the sole survivor.
        if step.dialog() == SOLO_ALLY_DIALOG {
            return false;
        }
        match (self, step) {
            (
                Self::Options { options, .. },
                SkillChoice::Option {
                    option,
                    option_count,
                    ..
                },
            ) => {
                (1..=options.len()).contains(&usize::from(*option))
                    && option_count.is_none_or(|count| usize::from(count) == options.len())
            }
            (Self::Targets { targets, .. }, SkillChoice::Target { target, .. }) => {
                targets.contains_key(target)
            }
            (Self::TwoTargets { .. }, SkillChoice::Side { .. }) => true,
            _ => false,
        }
    }

    fn valid(&self) -> bool {
        let count_valid = match self {
            Self::Options { options, .. } => matches!(options.len(), 2 | 3),
            Self::Targets { targets, .. } => {
                !targets.is_empty() && targets.keys().all(|slot| (1..=3).contains(slot))
            }
            Self::TwoTargets {
                two_targets: [left, right],
                ..
            } => {
                left[0]
                    .checked_add(left[2])
                    .is_some_and(|end| end <= FLOW_SIZE[0] / 2)
                    && right[0] >= FLOW_SIZE[0] / 2
            }
        };
        if !count_valid {
            return false;
        }
        let areas: Vec<_> = std::iter::once(self.title())
            .chain(self.buttons().into_iter().map(|(_, rect)| rect))
            .collect();
        areas.iter().all(|&[x, y, w, h]| {
            let [width, height] = FLOW_SIZE;
            (8..=width).contains(&w)
                && (8..=height).contains(&h)
                && x <= width - w
                && y <= height - h
        }) && areas.iter().enumerate().all(|(i, &[x, y, w, h])| {
            areas[i + 1..]
                .iter()
                .all(|&[a, b, c, d]| x + w <= a || a + c <= x || y + h <= b || b + d <= y)
        })
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoCasts {
    #[serde(default)]
    pub skills: Vec<AutoSkill>,
    #[serde(default)]
    pub nps: Vec<AutoNp>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoSkill {
    pub skill: Skill,
    pub if_enemy_target: Option<u8>,
    #[serde(default)]
    pub when: AutoCondition,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoNp {
    pub np: u8,
    pub if_enemy_target: Option<u8>,
    #[serde(default)]
    pub when: AutoCondition,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoCondition {
    #[serde(default)]
    pub priority_enemy: bool,
    pub actor: Option<String>,
}

fn valid_actor_id(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl AutoCondition {
    fn valid(&self) -> bool {
        self.actor.as_deref().is_none_or(valid_actor_id)
    }
}

impl AutoCasts {
    pub fn is_empty(&self) -> bool {
        self.skills.is_empty() && self.nps.is_empty()
    }

    pub(crate) fn conditions(&self) -> impl Iterator<Item = &AutoCondition> {
        self.skills
            .iter()
            .map(|rule| &rule.when)
            .chain(self.nps.iter().map(|rule| &rule.when))
    }

    fn validate(&self, mirrored: bool, path: &str) -> Result<()> {
        ensure!(
            mirrored || self.is_empty(),
            "{path}: mirrored: true が必要です"
        );
        let enemy = |n| (1..=3).contains(&n);
        let mut skills = HashSet::new();
        for (i, rule) in self.skills.iter().enumerate() {
            ensure!(
                rule.skill.valid()
                    && rule.if_enemy_target.is_none_or(enemy)
                    && rule.when.valid()
                    && skills.insert(rule.skill.key()),
                "{path}.skills[{i}]"
            );
        }
        let mut nps = HashSet::new();
        for (i, rule) in self.nps.iter().enumerate() {
            ensure!(
                (1..=3).contains(&rule.np)
                    && rule.if_enemy_target.is_none_or(enemy)
                    && rule.when.valid()
                    && nps.insert(rule.np),
                "{path}.nps[{i}]"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberSpam {
    #[serde(default)]
    pub skills: Vec<SpamSkill>,
    pub np: Option<SpamRule>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpamSkill {
    pub slot: u8,
    pub target: Option<SpamTarget>,
    pub waves: Option<Vec<u8>>,
    #[serde(default)]
    pub mode: SpamMode,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpamRule {
    pub waves: Option<Vec<u8>>,
    #[serde(default)]
    pub mode: SpamMode,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpamMode {
    #[default]
    Always,
    Danger,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(untagged)]
pub enum SpamTarget {
    Front(u8),
    OwnSlot(SpamOwnSlot),
    Side(AllySide),
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub enum SpamOwnSlot {
    #[serde(rename = "self")]
    OwnSlot,
}

impl SpamTarget {
    pub(crate) fn fixed_slot(self, front: u8) -> Option<u8> {
        match self {
            Self::Front(slot) => Some(slot),
            Self::OwnSlot(_) => Some(front),
            Self::Side(_) => None,
        }
    }
}

pub(crate) fn spam_wave(waves: Option<&[u8]>, wave: u8) -> bool {
    waves.is_none_or(|waves| waves.contains(&wave))
}

#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MasterSkill {
    pub slot: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choice: Option<SkillChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_change: Option<OrderChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_actor: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(try_from = "OrderChangeSlots")]
pub struct OrderChange {
    front: u8,
    back: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OrderChangeSlots {
    front: u8,
    back: u8,
}

impl TryFrom<OrderChangeSlots> for OrderChange {
    type Error = &'static str;

    fn try_from(slots: OrderChangeSlots) -> std::result::Result<Self, Self::Error> {
        Self::new(slots.front, slots.back)
    }
}

impl OrderChange {
    pub(crate) fn new(front: u8, back: u8) -> std::result::Result<Self, &'static str> {
        if !(1..=3).contains(&front) || !(4..=6).contains(&back) {
            return Err("order_change: 前衛は1〜3、控えは4〜6");
        }
        Ok(Self { front, back })
    }

    pub fn front(self) -> u8 {
        self.front
    }

    pub fn back(self) -> u8 {
        self.back
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderChangeRow {
    Front,
    Back,
}

impl OrderChangeRow {
    pub(crate) fn slot(self, change: OrderChange) -> u8 {
        match self {
            Self::Front => change.front(),
            Self::Back => change.back(),
        }
    }
}
#[derive(Debug, Deserialize, Serialize, Clone, PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
pub enum Action {
    CommandSpell { command_spell_np: u8 },
    Skill { skill: Skill },
    Transform { transform: Skill },
    SkillChoice { skill_choice: ChoiceSkill },
    MasterSkill { master_skill: MasterSkill },
    EnemyTarget { enemy_target: u8 },
    AutoTarget { auto_target: Vec<u8> },
    Np { np: u8 },
}
impl Action {
    pub(crate) fn targets_enemy(&self) -> bool {
        matches!(self, Self::EnemyTarget { .. } | Self::AutoTarget { .. })
    }

    pub(crate) fn after_actor(&self) -> Option<&str> {
        if let Self::MasterSkill { master_skill } = self {
            master_skill.after_actor.as_deref()
        } else {
            None
        }
    }

    pub(crate) fn servant_skill_key(&self) -> Option<u8> {
        match self {
            Self::Skill { skill } | Self::Transform { transform: skill } => Some(skill.key()),
            Self::SkillChoice { skill_choice } => Some(skill_choice.key()),
            _ => None,
        }
    }

    pub(crate) fn skill_choices(&self) -> &[SkillChoice] {
        match self {
            Self::SkillChoice { skill_choice } => &skill_choice.choices,
            Self::MasterSkill { master_skill } => master_skill.choice.as_slice(),
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    pub wave: u8,
    pub card_priority: Option<Priority>,
    pub rearrange_cards: Option<bool>,
    pub brave_chain: Option<BraveChain>,
    #[serde(default, deserialize_with = "read_servant_priority")]
    pub servant_priority: Option<Vec<ServantTarget>>,
    pub chain_priority: Option<Vec<Chain>>,
    #[serde(default)]
    pub cards_before_np: u8,
    pub actions: Vec<Action>,
    #[serde(default)]
    pub auto_casts: AutoCasts,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scroll_pages: Vec<crate::loot_pages::PageSpec>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub require_complete_grid: bool,
    #[serde(default)]
    pub templates: std::collections::BTreeMap<String, Vec<std::num::NonZeroU32>>,
    #[serde(default)]
    pub stop_at: std::collections::BTreeMap<String, std::num::NonZeroU32>,
    #[serde(default)]
    pub five_star_ce: bool,
    pub stop_at_materials: Option<MaterialGoal>,
    #[serde(default)]
    pub save_png: bool,
    #[serde(default, skip_serializing_if = "LootPngFormat::is_original")]
    pub png_format: LootPngFormat,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LootPngFormat {
    #[default]
    Original,
    GameArea,
    Calibrated,
}

impl LootPngFormat {
    fn is_original(&self) -> bool {
        *self == Self::Original
    }
}

pub(crate) const FIVE_STAR_CE: &str = "five_star_ce";

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialGoal {
    pub items: std::collections::BTreeSet<String>,
    pub total: std::num::NonZeroU32,
}

impl LootPolicy {
    pub(crate) fn complete_grid(&self) -> bool {
        self.require_complete_grid
            || self.five_star_ce
            || self.stop_at_materials.is_some()
            || !self.scroll_pages.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum FlowScreen {
    StorySkip,
    StoryConfirm,
    NetworkRetry,
    QuestReward,
    BondReward,
    CeDetails,
    Defeat,
    WithdrawConfirm,
    WithdrawResult,
    WithdrawEnd,
    FirstClearReward,
    QuestMenu,
    QuestOpen,
    InventoryFull,
    OutOfPods,
    PodConfirm,
    InterludeEnd,
}

impl FlowScreen {
    const WITHDRAWAL: [Self; 4] = [
        Self::Defeat,
        Self::WithdrawConfirm,
        Self::WithdrawResult,
        Self::WithdrawEnd,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::StorySkip => "story_skip",
            Self::StoryConfirm => "story_confirm",
            Self::NetworkRetry => "network_retry",
            Self::QuestReward => "quest_reward",
            Self::BondReward => "bond_reward",
            Self::CeDetails => "ce_details",
            Self::Defeat => "defeat",
            Self::WithdrawConfirm => "withdraw_confirm",
            Self::WithdrawResult => "withdraw_result",
            Self::WithdrawEnd => "withdraw_end",
            Self::FirstClearReward => "first_clear_reward",
            Self::QuestMenu => "quest_menu",
            Self::QuestOpen => "quest_open",
            Self::InventoryFull => "inventory_full",
            Self::OutOfPods => "out_of_pods",
            Self::PodConfirm => "pod_confirm",
            Self::InterludeEnd => "interlude_end",
        }
    }
}

pub(crate) const FLOW_SIZE: [usize; 2] = [697, 392];
pub(crate) const PARTY_SLOTS: u8 = 15;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlowPanel {
    pub anchor: [usize; 4],
    pub button: Option<[usize; 4]>,
    pub proof: Option<[usize; 4]>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shuffle {
    pub wave: u8,
    pub when: ShuffleWhen,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShuffleWhen {
    NoEffective,
    NoNpMatching,
}

#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(try_from = "u16")]
struct GestureMs(u16);

impl TryFrom<u16> for GestureMs {
    type Error = &'static str;

    fn try_from(ms: u16) -> Result<Self, Self::Error> {
        (ms <= 5000)
            .then_some(Self(ms))
            .ok_or("入力後の待機時間は0〜5000ms")
    }
}

#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GestureWait {
    tap_ms: GestureMs,
    swipe_ms: GestureMs,
}

impl GestureWait {
    pub(crate) fn milliseconds(self, swipe: bool) -> u16 {
        if swipe {
            self.swipe_ms.0
        } else {
            self.tap_ms.0
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Timing {
    pub gestures: GestureWait,
    pub servant_details_wait_ms: u16,
    pub wait_percent: u16,
    pub before_turn_ms: u16,
    pub raid_turn_delay_secs: u8,
    pub before_cards_ms: u16,
    pub after_swap_ms: u16,
    pub skill_ms: Option<u16>,
    pub card_ms: u16,
    pub scroll_ms: u16,
    pub skip_skill: bool,
    pub skip_clear: bool,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            gestures: GestureWait::default(),
            servant_details_wait_ms: 500,
            wait_percent: 100,
            before_turn_ms: 450,
            raid_turn_delay_secs: 0,
            before_cards_ms: 1600,
            after_swap_ms: 450,
            skill_ms: None,
            card_ms: 100,
            scroll_ms: 1200,
            skip_skill: true,
            skip_clear: true,
        }
    }
}
impl Timing {
    pub(crate) fn scaled(self, ms: u16) -> std::time::Duration {
        std::time::Duration::from_millis(
            (u64::from(ms) * u64::from(self.wait_percent)).div_ceil(100),
        )
    }
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            (25..=300).contains(&self.wait_percent),
            "timing.wait_percent: 25〜300"
        );
        ensure!(
            [
                self.servant_details_wait_ms,
                self.before_turn_ms,
                self.before_cards_ms,
                self.after_swap_ms,
                self.skill_ms.unwrap_or_default(),
                self.card_ms,
                self.scroll_ms
            ]
            .iter()
            .all(|v| *v <= 5000),
            "timing: 待機時間は0〜5000ms"
        );
        ensure!(
            self.raid_turn_delay_secs <= 60,
            "timing.raid_turn_delay_secs: 0〜60"
        );
        Ok(())
    }
}

// A 2x display doubles any rounding in the point-sized source, too.
// Only admit the extra pixel for an exact double of a valid source.
pub(crate) fn mirror_aspect(w: u64, h: u64) -> bool {
    if w > u64::from(u32::MAX) || h > u64::from(u32::MAX) {
        return false;
    }
    let error = (w * 440).abs_diff(h * 868);
    error <= 868 || (w.is_multiple_of(2) && h.is_multiple_of(2) && h >= 660 && error <= 1736)
}

/// Outer window and calibrated canvas in the same reference pixels.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MirrorCanvas {
    pub window: [u32; 2],
    pub crop: [u32; 4],
}
impl MirrorCanvas {
    pub fn resolve(&self, size: [u32; 2]) -> Result<[u32; 4]> {
        let [_, _, cw, ch] = self.crop.map(u64::from);
        let rect = self.resolve_window(size)?;
        let [_, _, width, height] = rect.map(u64::from);
        ensure!(
            mirror_aspect(cw, ch) && (330..=1320).contains(&height) && mirror_aspect(width, height),
            "mirror_canvas: 画像の範囲または倍率が未対応です"
        );
        Ok(rect)
    }
    pub(crate) fn resolve_window(&self, size: [u32; 2]) -> Result<[u32; 4]> {
        let [w, h] = self.window.map(u64::from);
        let [x, y, cw, ch] = self.crop.map(u64::from);
        let [a, b] = size.map(u64::from);
        ensure!(
            w > h
                && h > 0
                && x + cw <= w
                && y + ch <= h
                && a > b
                && b > 0
                && cw > 0
                && ch > 0
                && (a * h).abs_diff(b * w) <= w,
            "mirror_canvas: 登録した画面の縦横比または領域が不正です"
        );
        let sx = |v: u64| (v * a + w / 2) / w;
        let sy = |v: u64| (v * b + h / 2) / h;
        // Map both edges. Rounding an origin and a length separately can
        // push a crop touching the right or bottom edge outside the window.
        let rect = [sx(x), sy(y), sx(x + cw) - sx(x), sy(y + ch) - sy(y)];
        let [left, top, width, height] = rect;
        ensure!(
            left + width <= a && top + height <= b && width > 0 && height > 0,
            "mirror_canvas: 画像の範囲または倍率が未対応です"
        );
        Ok(rect.map(|v| v as u32))
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordWindow {
    First,
    Latest,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecordScope {
    /// The privacy-preserving default: only the battle surfaces needed to
    /// diagnose a turn are eligible for capture.
    #[default]
    Battle,
    /// Every identified game screen, one file a minute for up to an hour.
    Run,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quest {
    #[serde(default)]
    pub server: GameServer,
    pub servant_details: Option<ServantDetails>,
    #[serde(default)]
    pub transformation_forms: BTreeMap<u8, TransformationForms>,
    pub mirror_canvas: Option<MirrorCanvas>,
    #[serde(default)]
    pub timing: Timing,
    #[serde(default)]
    pub similarity: Similarity,
    pub shuffle: Option<Shuffle>,
    pub version: u8,
    pub quest: String,
    #[serde(default)]
    pub notes: String,
    pub party: String,
    pub party_selection: Option<u8>,
    pub runs: Runs,
    #[serde(default)]
    pub mirrored: bool,
    #[serde(default)]
    pub auto_choose_target: bool,
    #[serde(default)]
    pub confirm_departure: bool,
    #[serde(default)]
    pub apples: Vec<Apple>,
    #[serde(default)]
    pub allow_quartz: bool,
    #[serde(default)]
    pub initial_refill: bool,
    #[serde(default)]
    pub ap_cost: Option<u32>,
    pub ap_cap: Option<u32>,
    pub natural_ap_wait_secs: Option<std::num::NonZeroU32>,
    #[serde(default)]
    pub batch_refill: bool,
    pub support: Support,
    pub loot: Option<LootPolicy>,
    #[serde(default)]
    pub diagnostic_frames: u8,
    #[serde(default)]
    pub record_screen: bool,
    pub record_window: Option<RecordWindow>,
    #[serde(default)]
    pub record_scope: RecordScope,
    #[serde(default)]
    pub flow: BTreeMap<FlowScreen, FlowPanel>,
    pub command_spell: Option<crate::command_spell::Profile>,
    #[serde(default)]
    pub withdraw_on_defeat: bool,
    #[serde(default)]
    pub stop_on_first_clear_rewards: bool,
    #[serde(default)]
    pub stop_on_ce_get: bool,
    #[serde(default)]
    pub screenshot_bond: bool,
    #[serde(default)]
    pub card_order: CardOrder,
    #[serde(default = "priority")]
    pub card_priority: Priority,
    pub fga_card_priority: Option<String>,
    #[serde(default)]
    pub rearrange_cards: bool,
    #[serde(default)]
    pub brave_chain: BraveChain,
    #[serde(default, deserialize_with = "read_servant_priority")]
    pub servant_priority: Option<Vec<ServantTarget>>,
    #[serde(default)]
    pub card_owner_priority: Vec<u8>,
    #[serde(default)]
    pub skip_servant_face_card_check: bool,
    #[serde(default = "default_true")]
    pub treat_support_like_own_servant: bool,
    #[serde(default)]
    pub wave_cards: BTreeMap<u8, WaveCards>,
    #[serde(default)]
    pub skill_choice_dialogs: BTreeMap<String, SkillChoiceDialog>,
    #[serde(default)]
    pub spam: BTreeMap<String, MemberSpam>,
    pub turns: Vec<Turn>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(try_from = "u8")]
struct SimilarityPercent(u8);

impl TryFrom<u8> for SimilarityPercent {
    type Error = &'static str;

    fn try_from(percent: u8) -> std::result::Result<Self, Self::Error> {
        if (1..=100).contains(&percent) {
            Ok(Self(percent))
        } else {
            Err("similarity: 整数の1〜100を指定してください")
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Similarity {
    minimum: Option<SimilarityPercent>,
    mlb: Option<SimilarityPercent>,
    stage_counter: Option<SimilarityPercent>,
    np_card_type: Option<SimilarityPercent>,
    np_card_detection: Option<SimilarityPercent>,
}

impl Similarity {
    fn floor(self, default: f64, setting: Option<SimilarityPercent>) -> f64 {
        self.minimum
            .iter()
            .chain(&setting)
            .fold(default, |floor, percent| {
                floor.max(f64::from(percent.0) / 100.0)
            })
    }

    pub(crate) fn minimum(self, default: f64) -> f64 {
        self.floor(default, None)
    }

    pub(crate) fn mlb(self, default: f64) -> f64 {
        self.floor(default, self.mlb)
    }

    pub(crate) fn stage_counter(self, default: f64) -> f64 {
        self.floor(default, self.stage_counter)
    }

    pub(crate) fn np_card_type(self, default: f64) -> f64 {
        self.floor(default, self.np_card_type)
    }

    pub(crate) fn np_card_detection(self, default: f64) -> f64 {
        self.floor(default, self.np_card_detection)
    }

    pub(crate) fn checks_np_type(self) -> bool {
        self.np_card_type.is_some()
    }

    /// The configured percentages: minimum, mlb, stage_counter, np_card_type, np_card_detection.
    pub(crate) fn configured(self) -> [Option<u8>; 5] {
        [
            self.minimum,
            self.mlb,
            self.stage_counter,
            self.np_card_type,
            self.np_card_detection,
        ]
        .map(|percent| percent.map(|percent| percent.0))
    }

    /// The same settings with one of them, in `configured` order, left unset.
    pub(crate) fn without(mut self, index: usize) -> Self {
        let settings = [
            &mut self.minimum,
            &mut self.mlb,
            &mut self.stage_counter,
            &mut self.np_card_type,
            &mut self.np_card_detection,
        ];
        *settings[index] = None;
        self
    }
}
fn default_true() -> bool {
    true
}
fn distinct_chains(chains: &[Chain]) -> bool {
    chains.iter().collect::<HashSet<_>>().len() == chains.len()
}
pub fn parse(text: &str) -> Result<Quest> {
    let q = parse_for_inspect(text)?;
    ensure!(!q.turns.is_empty(), "turns: [] は inspect 専用です");
    Ok(q)
}

pub(crate) fn parse_for_inspect(text: &str) -> Result<Quest> {
    // Reject duplicate mapping keys before untagged actions can discard them.
    let raw: serde_yaml_ng::Value = serde_yaml_ng::from_str(text)?;
    let mut q: Quest = serde_yaml_ng::from_str(text).context("quest YAML")?;
    if let Some(order) = &q.fga_card_priority {
        ensure!(
            raw.get("card_priority").is_none()
                && q.wave_cards.values().all(|w| w.card_priority.is_none()),
            "fga_card_priority: 全体・Wave別のcard_priorityと同時指定できません"
        );
        let rows = parse_fga_priority(order)?;
        ensure!(
            rows.len() <= q.turns.last().map_or(0, |t| usize::from(t.wave)),
            "fga_card_priority: Wave数を超えています"
        );
        // FGA repeats the last row for any remaining waves. Keep turn overrides local.
        let (last, earlier) = rows.split_last().context("fga_card_priority")?;
        q.card_priority = *last;
        for (index, priority) in earlier.iter().enumerate() {
            q.wave_cards
                .entry((index + 1) as u8)
                .or_default()
                .card_priority = Some(*priority);
        }
    }
    q.timing.validate()?;
    ensure!(
        q.mirrored || !q.similarity.checks_np_type(),
        "similarity.np_card_type: mirrored: true が必要です"
    );
    crate::command_spell::validate(&q)?;
    if let Some(slot) = q.party_selection {
        ensure!(
            q.mirrored
                && !q.turns.is_empty()
                && (1..=PARTY_SLOTS).contains(&slot)
                && q.support.routes.iter().all(|route| route.party.is_none()),
            "party_selection: ミラーリングで固定編成の枠番号1〜15を指定してください"
        );
    }
    ensure!(
        !q.auto_choose_target || q.mirrored,
        "auto_choose_target はミラーリングのみ"
    );
    ensure!(
        q.servant_details.is_none() || q.mirrored,
        "servant_details はミラーリングのみ"
    );
    for (&slot, spec) in &q.transformation_forms {
        let [x, y, w, h] = spec.area;
        ensure!(
            q.mirrored
                && (1..=3).contains(&slot)
                && w >= 8
                && h >= 8
                && x.saturating_add(w) <= 697
                && y.saturating_add(h) <= 392,
            "transformation_forms の前衛か画像範囲が不正です"
        );
    }
    if let Some(details) = &q.servant_details {
        details.validate()?;
    }
    if let Some(canvas) = q.mirror_canvas {
        ensure!(q.mirrored, "mirror_canvas requires mirrored: true");
        canvas.resolve(canvas.window)?;
    }
    ensure!(
        q.record_screen || q.record_window.is_none(),
        "record_window には record_screen: true が必要です"
    );
    ensure!(
        q.record_screen || q.record_scope == RecordScope::Battle,
        "record_scope: run には record_screen: true が必要です"
    );
    ensure!(
        q.record_scope == RecordScope::Battle || q.record_window != Some(RecordWindow::Latest),
        "record_scope: run は開始から記録します。record_window: latest と併用できません"
    );
    ensure!(q.diagnostic_frames <= 100, "diagnostic_frames: 0〜100");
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
    ensure!(
        q.card_owner_priority.is_empty()
            || (q.mirrored
                && q.card_owner_priority.iter().all(|n| (1..=3).contains(n))
                && q.card_owner_priority.iter().collect::<HashSet<_>>().len()
                    == q.card_owner_priority.len()),
        "card_owner_priority: ミラーリングで前衛の枠番号1〜3を重複なく指定してください"
    );
    validate_servant_priority(q.servant_priority.as_deref(), q.mirrored)?;
    ensure!(
        !q.skip_servant_face_card_check
            || q.servant_details
                .as_ref()
                .is_none_or(|d| d.np_color.is_none()),
        "servant_details.np_color と顔確認の省略は併用できません"
    );
    ensure!(
        !q.skip_servant_face_card_check
            || (q.treat_support_like_own_servant && !q.uses_card_owner_policy()),
        "skip_servant_face_card_check: 所属指定、Brave、所属シャッフル、サポート印の照合とは併用できません"
    );
    ensure!(
        q.mirrored || q.treat_support_like_own_servant,
        "treat_support_like_own_servant: false はミラーリングのみ"
    );
    let quartz = q.apples.iter().find(|a| a.kind == Fruit::Quartz);
    ensure!(
        match quartz {
            None => !q.allow_quartz,
            Some(item) =>
                q.allow_quartz
                    && q.mirrored
                    && q.confirm_departure
                    && item.limit > 0
                    && item.batch_max.is_none(),
        },
        "聖晶石には allow_quartz: true、ミラーリング、出撃確認、正の上限が必要です。まとめて使用できません"
    );
    let mirrored_recovery = q.mirrored && q.apples.iter().any(|a| a.limit > 0);
    ensure!(
        !q.initial_refill || (mirrored_recovery && q.flow.contains_key(&FlowScreen::QuestMenu)),
        "initial_refill: ミラーリングのクエスト一覧とりんご上限が必要です"
    );
    ensure!(
        q.ap_cap.is_none_or(|cap| (1..=999).contains(&cap))
            && (!(mirrored_recovery || q.natural_ap_wait_secs.is_some())
                || q.ap_cost
                    .is_some_and(|cost| (1..=q.ap_cap.unwrap_or(999)).contains(&cost))),
        "ap_cost must be positive and at most ap_cap for mirrored recovery"
    );
    ensure!(
        q.natural_ap_wait_secs
            .is_none_or(|seconds| q.mirrored && seconds.get() <= 86_400),
        "natural_ap_wait_secs requires mirrored mode and a timeout of 1–86400 seconds"
    );
    ensure!(
        !(q.batch_refill || q.apples.iter().any(|a| a.batch_max.is_some())) || q.mirrored,
        "batch recovery requires mirrored mode"
    );
    if let Some(loot) = &q.loot {
        ensure!(
            loot.save_png || loot.png_format != LootPngFormat::GameArea,
            "loot.png_format: game_area には save_png: true が必要です"
        );
        if loot.png_format == LootPngFormat::Calibrated {
            ensure!(
                loot.save_png && q.mirrored,
                "loot.png_format: calibrated には save_png: true と mirrored: true が必要です"
            );
        }
        if !loot.scroll_pages.is_empty() {
            ensure!(
                q.mirrored,
                "戦利品の複数ページにはミラーリングと全枠照合が必要です"
            );
            crate::loot_pages::validate(&loot.scroll_pages)?;
        }
        ensure!(
            (loot.save_png || loot.five_star_ce || !loot.templates.is_empty())
                && (!loot.five_star_ce || !loot.templates.contains_key(FIVE_STAR_CE))
                && loot.stop_at.keys().all(|key| {
                    loot.templates.contains_key(key) || (loot.five_star_ce && key == FIVE_STAR_CE)
                })
                && loot.stop_at_materials.as_ref().is_none_or(|goal| {
                    !goal.items.is_empty()
                        && goal
                            .items
                            .iter()
                            .all(|key| loot.templates.contains_key(key))
                })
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
    ensure!(
        q.flow.contains_key(&FlowScreen::StorySkip)
            == q.flow.contains_key(&FlowScreen::StoryConfirm),
        "flow の story_skip と story_confirm は両方登録してください"
    );
    ensure!(
        q.stop_on_first_clear_rewards == q.flow.contains_key(&FlowScreen::FirstClearReward),
        "初回クリア報酬には stop_on_first_clear_rewards と flow.first_clear_reward が必要です"
    );
    ensure!(
        !q.stop_on_ce_get
            || q.flow
                .get(&FlowScreen::CeDetails)
                .is_some_and(|p| p.button.is_some()),
        "stop_on_ce_get には flow.ce_details の識別画像とボタン画像が必要です"
    );
    for screen in FlowScreen::WITHDRAWAL {
        let panel = q.flow.get(&screen);
        if q.withdraw_on_defeat {
            ensure!(
                panel.is_some_and(|p| p.button.is_some() == (screen != FlowScreen::WithdrawEnd)),
                "撤退には flow {} の画面と所定のボタン設定が必要です",
                screen.label()
            );
        } else {
            ensure!(
                panel.is_none_or(|p| screen == FlowScreen::Defeat && p.button.is_none()),
                "撤退には withdraw_on_defeat の有効化が必要です"
            );
        }
    }
    ensure!(
        !q.flow.contains_key(&FlowScreen::QuestOpen) || q.flow.contains_key(&FlowScreen::QuestMenu),
        "quest_open には quest_menu の登録が必要です"
    );
    for (&screen, panel) in &q.flow {
        let valid = |[x, y, w, h]: [usize; 4]| {
            (8..=FLOW_SIZE[0]).contains(&w)
                && (8..=FLOW_SIZE[1]).contains(&h)
                && x <= FLOW_SIZE[0] - w
                && y <= FLOW_SIZE[1] - h
        };
        let [ax, ay, aw, ah] = panel.anchor;
        let separate_mark = |[x, y, w, h]: [usize; 4]| {
            valid([x, y, w, h]) && (ax + aw <= x || x + w <= ax || ay + ah <= y || y + h <= ay)
        };
        ensure!(
            valid(panel.anchor)
                && if screen == FlowScreen::FirstClearReward {
                    panel.button.is_none() && panel.proof.is_some_and(separate_mark)
                } else if matches!(screen, FlowScreen::QuestMenu | FlowScreen::QuestOpen) {
                    panel.button.is_some_and(separate_mark)
                        && panel.proof.is_some_and(|p| {
                            let Some([x, y, w, h]) = panel.button else {
                                return false;
                            };
                            separate_mark(p)
                                && (x + w <= p[0]
                                    || p[0] + p[2] <= x
                                    || y + h <= p[1]
                                    || p[1] + p[3] <= y)
                        })
                } else if matches!(
                    screen,
                    FlowScreen::InventoryFull | FlowScreen::OutOfPods | FlowScreen::PodConfirm
                ) {
                    panel.proof.is_none() && panel.button.is_none()
                } else {
                    panel.proof.is_none() && panel.button.is_none_or(separate_mark)
                },
            "flow {} の画面・ボタン・照合用画像の位置が不正です",
            screen.label()
        );
    }
    ensure!(q.card_priority.valid(), "card_priority");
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
    validate_preferred_ces(
        &s.preferred_ces,
        s.require_both_normal_and_reward_match,
        s.grand,
    )
    .context("support")?;
    use crate::native_vision::support::CropKind::*;
    if let Some(fga) = &s.fga_preferred {
        ensure!(
            s.mode == SupportMode::Preferred,
            "fga_preferred requires mode: preferred"
        );
        let chooses_servant = s.servant.is_some()
            || !fga.servants.is_empty()
            || s.images.contains_key(&Portrait)
            || s.routes.iter().any(|route| route.servant.is_some());
        let chooses_ce = s.ce.is_some() || !s.preferred_ces.is_empty();
        ensure!(
            chooses_servant || chooses_ce,
            "fga_preferred requires a servant or CE preference"
        );
        ensure!(
            chooses_ce == fga.equipped_ces.is_empty(),
            "equipped_ces は共通の ce または preferred_ces を指定しない場合に設定してください"
        );
        for names in [&fga.servants, &fga.friend_names, &fga.equipped_ces] {
            let mut seen = std::collections::HashSet::new();
            ensure!(
                names
                    .iter()
                    .all(|name| !name.trim().is_empty() && seen.insert(name)),
                "fga_preferred に空の候補名または重複があります"
            );
        }
    }
    ensure!(
        s.images.values().all(|n| !n.trim().is_empty()),
        "サポート画像の登録名が空です"
    );
    ensure!(
        !s.images.contains_key(&NormalCe)
            || !(s.grand
                || [GrandCe1, GrandCe2, GrandCe3]
                    .iter()
                    .any(|k| s.images.contains_key(k))),
        "通常礼装と冠位の画像は併用できません"
    );
    ensure!(
        !s.also_check_all
            || (s.mode == SupportMode::Preferred
                && s.class_tab.is_some_and(|tab| tab != SupportClass::All)),
        "also_check_all requires a specific preferred class tab"
    );
    ensure!(
        s.swipes_per_update.is_none() || (s.mode == SupportMode::Preferred && q.mirrored),
        "swipes_per_update requires mirrored preferred mode"
    );
    ensure!(
        s.mode != SupportMode::Manual || s.class_tab.is_none(),
        "manual support cannot select a class tab"
    );
    ensure!(
        s.fallback.is_none() || s.mode == SupportMode::Preferred,
        "support.fallback requires mode: preferred"
    );
    ensure!(
        s.fallback != Some(SupportFallback::First) || (q.mirrored && s.routes.is_empty()),
        "先頭への代替はミラーリングと固定の編成・戦術が必要です"
    );
    ensure!(
        s.mode != SupportMode::First || s.routes.is_empty(),
        "先頭選択とサポート別戦術は併用できません"
    );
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
        s.bond_ce_effect.is_none() || (s.grand && !s.require_bond_np50),
        "support.bond_ce_effect requires grand: true and cannot be combined with require_bond_np50"
    );
    ensure!(
        s.reward_mlb.is_none() || s.reward_ce.is_some(),
        "reward_mlb requires reward_ce"
    );
    if !s.routes.is_empty() {
        let per_route_slot = s.routes.iter().any(|r| r.party_selection.is_some());
        if per_route_slot {
            let mut slots = BTreeMap::new();
            let mut parties = BTreeMap::new();
            for route in &s.routes {
                ensure!(
                    q.mirrored
                        && q.party_selection.is_none()
                        && route.party.is_some()
                        && !route.repeat_only
                        && parties
                            .insert(route.party_selection, (&route.party, &route.servant))
                            .is_none_or(|old| old == (&route.party, &route.servant))
                        && route.servant.is_some()
                        && route
                            .party_selection
                            .is_some_and(|slot| (1..=PARTY_SLOTS).contains(&slot))
                        && slots
                            .insert(route.party.as_ref(), route.party_selection)
                            .is_none_or(|old| old == route.party_selection),
                    "support.routes[].party_selection: 各枠1〜15を1つの編成名・サポートに対応させてください。連続専用の分岐は使えません"
                );
            }
        }
        let multi = s.servant.is_none()
            && s.routes
                .iter()
                .all(|r| r.servant.as_ref().is_some_and(|v| !v.trim().is_empty()));
        ensure!(
            (q.confirm_departure && matches!(q.runs, Runs::Count(_)))
                || (multi
                    && q.mirrored
                    && s.friends_only
                    && s.grand
                    && !q.confirm_departure
                    && matches!(q.runs, Runs::Unlimited)),
            "分岐には回数指定と出撃確認、または冠位フレンド限定の自動分岐設定が必要です"
        );
        ensure!(
            multi || (s.servant.is_some() && s.routes.iter().all(|r| r.servant.is_none())),
            "共通のサーヴァントと分岐別のサーヴァントは混在できません"
        );
        ensure!(
            s.ce.is_none() && s.mlb.is_none(),
            "routes と共通礼装条件は併用できません"
        );
        for (i, route) in s.routes.iter().enumerate() {
            validate_preferred_ces(
                &route.preferred_ces,
                route.require_both_normal_and_reward_match,
                s.grand,
            )
            .with_context(|| format!("support.routes[{i}]"))?;
            let bond_effect = s.bond_ce_effect.or(route.bond_ce_effect);
            let require_np50 = s.require_bond_np50 || route.require_bond_np50;
            ensure!(
                bond_effect.is_none() || (s.grand && !require_np50),
                "support.routes[{i}].bond_ce_effect requires grand: true and cannot be combined with require_bond_np50"
            );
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
                ensure!(!ce.trim().is_empty(), "分岐の礼装を指定してください");
            }
        }
    }
    ensure!(
        q.skill_choice_dialogs.is_empty()
            || (q.mirrored
                && q.skill_choice_dialogs
                    .iter()
                    .all(|(id, panel)| valid_actor_id(id)
                        && panel.valid()
                        && (id != SOLO_ALLY_DIALOG || matches!(panel, SkillChoiceDialog::Targets {targets,..} if targets.keys().copied().eq([2])))
                        && (id != TWO_ALLY_DIALOG
                            || matches!(panel, SkillChoiceDialog::TwoTargets { .. })))),
        "skill_choice_dialogs: ミラーリングで対象枠または2〜3個の選択肢と重ならない範囲を指定してください"
    );
    let mut wave = 0;
    for (i, t) in q.turns.iter().enumerate() {
        ensure!(
            t.wave > 0 && t.wave >= wave && t.wave - wave <= 1,
            "turns[{i}].wave"
        );
        wave = t.wave;
        ensure!(
            t.card_priority.is_none_or(Priority::valid),
            "turns[{i}].card_priority"
        );
        ensure!(
            t.chain_priority.as_deref().is_none_or(distinct_chains),
            "turns[{i}].chain_priority に重複があります"
        );
        validate_servant_priority(t.servant_priority.as_deref(), q.mirrored)
            .with_context(|| format!("turns[{i}]"))?;
        if let Some(f) = &t.if_enemies_remain {
            validate_servant_priority(f.servant_priority.as_deref(), q.mirrored)
                .with_context(|| format!("turns[{i}].if_enemies_remain"))?;
            ensure!(
                f.max_turns > 0
                    && f.card_priority.is_none_or(Priority::valid)
                    && f.chain_priority.as_deref().is_none_or(distinct_chains)
                    && q.turns.get(i + 1).is_none_or(|n| n.wave != wave),
                "turns[{i}].if_enemies_remain"
            );
            f.auto_casts.validate(
                q.mirrored,
                &format!("turns[{i}].if_enemies_remain.auto_casts"),
            )?;
        }
        t.auto_casts
            .validate(q.mirrored, &format!("turns[{i}].auto_casts"))?;
        validate_actions(&q, t, &t.actions, &format!("turns[{i}]"))?;
    }
    ensure!(
        q.mirrored || q.spam.is_empty(),
        "spam: mirrored: true が必要です"
    );
    let valid_waves = |waves: Option<&[u8]>| {
        waves.is_none_or(|waves| {
            !waves.is_empty()
                && waves.iter().all(|value| (1..=wave).contains(value))
                && waves.iter().collect::<HashSet<_>>().len() == waves.len()
        })
    };
    for (actor, member) in &q.spam {
        let mut skills = HashSet::new();
        ensure!(
            valid_actor_id(actor)
                && (!member.skills.is_empty() || member.np.is_some())
                && member.skills.iter().all(|rule| {
                    (1..=3).contains(&rule.slot)
                        && skills.insert(rule.slot)
                        && !matches!(rule.target, Some(SpamTarget::Front(slot)) if !(1..=3).contains(&slot))
                        && valid_waves(rule.waves.as_deref())
                })
                && member.np.as_ref().is_none_or(|rule| valid_waves(rule.waves.as_deref())),
            "spam.{actor}: 識別子・スキル枠・対象枠・Waveの設定が不正です"
        );
        ensure!(
            !member
                .skills
                .iter()
                .any(|rule| matches!(rule.target, Some(SpamTarget::Side(_))))
                || matches!(
                    q.skill_choice_dialogs.get(TWO_ALLY_DIALOG),
                    Some(SkillChoiceDialog::TwoTargets { .. })
                ),
            "spam.{actor}: 左右対象には skill_choice_dialogs.single-target-two が必要です"
        );
    }
    if let Some(rule) = q.shuffle {
        let actions = q.turns.iter().flat_map(|turn| &turn.actions).chain(
            q.support
                .routes
                .iter()
                .flat_map(|route| route.actions.iter().flatten()),
        );
        ensure!(
            q.mirrored
                && (1..=wave).contains(&rule.wave)
                && !actions
                    .into_iter()
                    .any(|a| matches!(a,Action::MasterSkill{master_skill} if master_skill.slot==3)),
            "shuffle: ミラーの対象Waveと未使用の魔術礼装第3スキルが必要です"
        );
    }
    for (&n, cards) in &q.wave_cards {
        validate_servant_priority(cards.servant_priority.as_deref(), q.mirrored)
            .with_context(|| format!("wave_cards[{n}]"))?;
        ensure!(
            (1..=wave).contains(&n)
                && cards.card_priority.is_none_or(Priority::valid)
                && distinct_chains(&cards.chain_priority)
                && (cards.fga_chain_priority_enabled.is_none() || q.card_order == CardOrder::Fga)
                && (cards.fga_chain_priority_enabled != Some(false)
                    || cards.chain_priority.is_empty()),
            "wave_cards[{n}]"
        );
    }
    ensure!(
        q.mirrored || !q.brave_modes().any(|mode| *mode != BraveChain::None),
        "brave_chain: mirrored: true が必要です"
    );
    for (i, route) in s.routes.iter().enumerate() {
        if let (Some(t), Some(actions)) = (q.turns.first(), &route.actions) {
            validate_actions(&q, t, actions, &format!("support.routes[{i}]"))?;
        }
    }
    Ok(q)
}

fn validate_actions(q: &Quest, t: &Turn, actions: &[Action], path: &str) -> Result<()> {
    let mut nps = HashSet::new();
    for (j, act) in actions.iter().enumerate() {
        let valid = |n: u8| (1..=3).contains(&n);
        if let Action::SkillChoice { skill_choice } = act {
            skill_choice
                .validate(&q.skill_choice_dialogs)
                .with_context(|| format!("{path}.actions[{j}]"))?;
        }
        ensure!(
            match act {
                Action::CommandSpell { command_spell_np } =>
                    nps.is_empty()
                        && q.command_spell
                            .as_ref()
                            .is_some_and(|p| p.slot == *command_spell_np),
                Action::Skill { skill } => nps.is_empty() && skill.valid(),
                Action::Transform { transform } =>
                    nps.is_empty()
                        && transform.valid()
                        && transform.target.is_none()
                        && q.transformation_forms.contains_key(&transform.servant),
                Action::SkillChoice { skill_choice } =>
                    q.mirrored
                        && nps.is_empty()
                        && (!skill_choice.transform
                            || q.transformation_forms.contains_key(&skill_choice.servant)),
                Action::MasterSkill { master_skill: m } =>
                    nps.is_empty()
                        && valid(m.slot)
                        && m.target.is_none_or(valid)
                        && m.choice.as_ref().is_none_or(|choice| q.mirrored
                            && m.target.is_none()
                            && m.order_change.is_none()
                            && matches!(
                                choice,
                                SkillChoice::Option { .. } | SkillChoice::Side { .. }
                            )
                            && q.skill_choice_dialogs
                                .get(choice.dialog())
                                .is_some_and(|layout| layout.accepts(choice)))
                        && m.after_actor.as_ref().is_none_or(|name| q.mirrored
                            && m.order_change.is_some()
                            && valid_actor_id(name))
                        && (m.order_change.is_none() || (m.slot == 3 && m.target.is_none())),
                Action::EnemyTarget { enemy_target } =>
                    nps.is_empty() && (1..=6).contains(enemy_target),
                Action::AutoTarget { auto_target } =>
                    q.mirrored
                        && nps.is_empty()
                        && !auto_target.is_empty()
                        && auto_target.iter().copied().all(valid)
                        && auto_target.iter().collect::<HashSet<_>>().len() == auto_target.len(),
                Action::Np { np } => valid(*np) && nps.insert(*np),
            },
            "{path}.actions[{j}]"
        );
    }
    ensure!(
        t.cards_before_np == 0
            || (!nps.is_empty() && usize::from(t.cards_before_np) + nps.len() <= 3),
        "{path}.cards_before_np: 宝具を指定し、先行カードと宝具を合計3枚以内にしてください"
    );
    Ok(())
}

impl Quest {
    pub fn routed_parties(&self) -> bool {
        self.support
            .routes
            .iter()
            .any(|r| r.party_selection.is_some())
    }
    pub fn repeat_slot_allowed(&self, slot: Option<u8>) -> bool {
        !self.routed_parties()
            || slot.is_some()
                && self
                    .support
                    .routes
                    .iter()
                    .any(|r| !r.repeat_only && r.party_selection == slot)
    }
    pub(crate) fn automatic_casts(&self) -> impl Iterator<Item = &AutoCasts> {
        self.turns.iter().flat_map(|t| {
            std::iter::once(&t.auto_casts).chain(t.if_enemies_remain.iter().map(|f| &f.auto_casts))
        })
    }

    pub fn spam_active(&self, wave: u8) -> bool {
        self.spam.values().any(|member| {
            member
                .skills
                .iter()
                .any(|rule| spam_wave(rule.waves.as_deref(), wave))
                || member
                    .np
                    .as_ref()
                    .is_some_and(|rule| spam_wave(rule.waves.as_deref(), wave))
        })
    }

    fn servant_targets(&self) -> impl Iterator<Item = &ServantTarget> {
        self.servant_priority
            .iter()
            .flatten()
            .chain(
                self.wave_cards
                    .values()
                    .flat_map(|wave| wave.servant_priority.iter().flatten()),
            )
            .chain(self.turns.iter().flat_map(|turn| {
                turn.servant_priority.iter().flatten().chain(
                    turn.if_enemies_remain
                        .iter()
                        .flat_map(|follow| follow.servant_priority.iter().flatten()),
                )
            }))
    }

    pub(crate) fn uses_servant_priority(&self) -> bool {
        self.servant_targets().next().is_some()
    }

    pub(crate) fn cast_actors(&self) -> std::collections::BTreeSet<String> {
        self.automatic_casts()
            .flat_map(AutoCasts::conditions)
            .filter_map(|condition| condition.actor.clone())
            .chain(self.spam.keys().cloned())
            .chain(
                self.turns
                    .iter()
                    .flat_map(|t| &t.actions)
                    .chain(
                        self.support
                            .routes
                            .iter()
                            .filter(|r| r.party.is_none())
                            .filter_map(|r| r.actions.as_ref())
                            .flatten(),
                    )
                    .filter_map(Action::after_actor)
                    .map(str::to_owned),
            )
            .chain(self.servant_targets().filter_map(|target| match target {
                ServantTarget::Named { actor } => Some(actor.clone()),
                ServantTarget::Front(_) => None,
            }))
            .collect()
    }

    pub(crate) fn brave_modes(&self) -> impl Iterator<Item = &BraveChain> {
        std::iter::once(&self.brave_chain)
            .chain(
                self.wave_cards
                    .values()
                    .filter_map(|w| w.brave_chain.as_ref()),
            )
            .chain(self.turns.iter().flat_map(|t| {
                t.brave_chain.iter().chain(
                    t.if_enemies_remain
                        .iter()
                        .filter_map(|f| f.brave_chain.as_ref()),
                )
            }))
    }

    pub(crate) fn detail_scan(&self) -> Option<&ServantDetails> {
        self.servant_details
            .as_ref()
            .filter(|_| !self.skip_servant_face_card_check)
    }

    pub(crate) fn card_chains(&self) -> impl Iterator<Item = &Chain> {
        self.wave_cards
            .values()
            .flat_map(|cards| &cards.chain_priority)
            .chain(self.turns.iter().flat_map(|turn| {
                turn.chain_priority.iter().flatten().chain(
                    turn.if_enemies_remain
                        .iter()
                        .filter_map(|follow| follow.chain_priority.as_ref())
                        .flatten(),
                )
            }))
    }

    pub(crate) fn uses_card_owner_policy(&self) -> bool {
        self.uses_servant_priority()
            || !self.card_owner_priority.is_empty()
            || self.brave_modes().any(|mode| *mode != BraveChain::None)
            || self.requires_card_owner_templates()
            || self.card_chains().any(|chain| *chain == Chain::Brave)
    }

    pub(crate) fn requires_card_owner_templates(&self) -> bool {
        if self
            .shuffle
            .is_some_and(|rule| matches!(rule.when, ShuffleWhen::NoNpMatching))
        {
            return true;
        }
        let needs_owners = |mode| matches!(mode, BraveChain::Always | BraveChain::Avoid);
        if self.card_order == CardOrder::Native {
            return self.brave_modes().copied().any(needs_owners);
        }
        self.turns.iter().any(|t| {
            let for_scope = |chains, brave| {
                let wave = self.wave_cards.get(&t.wave);
                let fga_without_chains = self.fga_without_chains(wave, chains);
                let chains = Self::resolved_chains(wave, chains);
                self.avoid_order_by_owner(chains)
                    || needs_owners(self.resolved_brave(wave, brave, fga_without_chains))
            };
            for_scope(t.chain_priority.as_deref(), t.brave_chain)
                || t.if_enemies_remain.as_ref().is_some_and(|follow| {
                    for_scope(follow.chain_priority.as_deref(), follow.brave_chain)
                })
        })
    }

    pub(crate) fn uses_card_affinity(&self) -> bool {
        matches!(
            self.shuffle,
            Some(Shuffle {
                when: ShuffleWhen::NoEffective,
                ..
            })
        ) || std::iter::once(self.card_priority)
            .chain(self.wave_cards.values().filter_map(|w| w.card_priority))
            .chain(self.turns.iter().flat_map(|t| {
                t.card_priority
                    .into_iter()
                    .chain(t.if_enemies_remain.as_ref().and_then(|f| f.card_priority))
            }))
            .any(Priority::uses_affinity)
    }

    fn resolved_chains<'a>(
        wave: Option<&'a WaveCards>,
        chains: Option<&'a [Chain]>,
    ) -> &'a [Chain] {
        chains
            .or(wave.map(|w| w.chain_priority.as_slice()))
            .unwrap_or_default()
    }

    fn avoid_order_by_owner(&self, chains: &[Chain]) -> bool {
        self.mirrored && self.card_order == CardOrder::Fga && chains.contains(&Chain::Avoid)
    }

    fn fga_without_chains(&self, wave: Option<&WaveCards>, turn_chains: Option<&[Chain]>) -> bool {
        let enabled = turn_chains.map(|chains| !chains.is_empty()).or_else(|| {
            wave.map(|cards| {
                cards
                    .fga_chain_priority_enabled
                    .unwrap_or(!cards.chain_priority.is_empty())
            })
        });
        self.card_order
            .fga_without_chains(enabled.unwrap_or_default())
    }

    fn resolved_brave(
        &self,
        wave: Option<&WaveCards>,
        brave: Option<BraveChain>,
        fga_without_chains: bool,
    ) -> BraveChain {
        let brave = brave
            .or(wave.and_then(|w| w.brave_chain))
            .unwrap_or(self.brave_chain);
        if fga_without_chains && brave == BraveChain::Always {
            BraveChain::WithNp
        } else {
            brave
        }
    }

    pub(crate) fn card_policy<'a>(
        &'a self,
        wave: u8,
        priority: Option<Priority>,
        chains: Option<&'a [Chain]>,
        rearrange: Option<bool>,
        brave: Option<BraveChain>,
        servants: Option<&'a [ServantTarget]>,
    ) -> CardPolicy<'a> {
        let wave_cards = self.wave_cards.get(&wave);
        let fga_without_chains = self.fga_without_chains(wave_cards, chains);
        let chains = Self::resolved_chains(wave_cards, chains);
        CardPolicy {
            priority: priority
                .or(wave_cards.and_then(|w| w.card_priority))
                .unwrap_or(self.card_priority),
            chains,
            fga_without_chains,
            avoid_order_by_owner: self.avoid_order_by_owner(chains),
            rearrange: rearrange
                .or(wave_cards.and_then(|w| w.rearrange_cards))
                .unwrap_or(self.rearrange_cards),
            brave: self.resolved_brave(wave_cards, brave, fga_without_chains),
            servants: servants
                .or(wave_cards.and_then(|w| w.servant_priority.as_deref()))
                .or(self.servant_priority.as_deref()),
        }
    }

    pub(crate) fn fga_friend_badges(&self) -> bool {
        self.support.fga_preferred.is_some()
            && self.support.friends_only
            && (self.support.routes.is_empty() || self.confirm_departure)
    }

    // A slot number identifies a position, not the same servant across parties.
    // Keep explicit form checks for quests without a party split.
    pub(crate) fn uses_form(&self, slot: u8) -> bool {
        !self.support.routes.iter().any(|r| r.party.is_some())
            || self
                .turns
                .iter()
                .flat_map(|t| &t.actions)
                .chain(
                    self.support
                        .routes
                        .iter()
                        .filter(|r| r.party.as_ref() == Some(&self.party))
                        .filter_map(|r| r.actions.as_ref())
                        .flatten(),
                )
                .any(|a| match a {
                    Action::Transform { transform } => transform.servant == slot,
                    Action::SkillChoice { skill_choice } => {
                        skill_choice.transform && skill_choice.servant == slot
                    }
                    _ => false,
                })
    }

    pub fn battle_variant(&self, index: usize) -> Option<Self> {
        let route = self.support.routes.get(index)?;
        let mut q = self.clone();
        q.party = route.party.clone()?;
        q.party_selection = route.party_selection;
        q.turns.first_mut()?.actions = route.actions.clone()?;
        q.support.servant = route.servant.clone();
        let mut forms = std::mem::take(&mut q.transformation_forms);
        forms.retain(|&slot, _| q.uses_form(slot));
        q.transformation_forms = forms;
        q.support.routes.clear();
        // AP, interruptions and support recognition use the parent catalog.
        q.support.bond_ce_effect = None;
        q.support.fga_preferred = None;
        q.support.preferred_ces.clear();
        q.support.require_both_normal_and_reward_match = false;
        q.apples.clear();
        q.allow_quartz = false;
        q.initial_refill = false;
        q.loot = None;
        q.flow.clear();
        q.stop_on_first_clear_rewards = false;
        q.withdraw_on_defeat = false;
        q.batch_refill = false;
        q.natural_ap_wait_secs = None;
        Some(q)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServantDetails {
    pub open: [[usize; 4]; 3],
    pub identity: [usize; 4],
    pub tab: [usize; 4],
    pub info: [usize; 4],
    pub close: [usize; 4],
    pub face: [usize; 2],
    pub np_color: Option<[usize; 4]>,
    #[serde(default)]
    pub np_change_turns: Vec<u8>,
}

impl ServantDetails {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.np_change_turns.is_empty()
                || (self.np_color.is_some()
                    && self
                        .np_change_turns
                        .iter()
                        .enumerate()
                        .all(|(i, n)| *n > 0 && !self.np_change_turns[..i].contains(n))),
            "宝具色の変更表示には np_color と重複しない正の残りターン数が必要です"
        );
        let [x, y] = self.face;
        let face = [x, y, 23, 25];
        for [x, y, w, h] in self
            .open
            .into_iter()
            .chain([self.identity, self.tab, self.info, self.close, face])
            .chain(self.np_color)
        {
            ensure!(
                w >= 8 && h >= 8 && x.saturating_add(w) <= 697 && y.saturating_add(h) <= 392,
                "詳細の画像範囲が不正です"
            );
        }
        ensure!(
            self.open.windows(2).all(|m| m[0][0] + m[0][2] <= m[1][0]),
            "詳細を開く位置は左から前衛順に登録してください"
        );
        let disjoint = |[x, y, w, h]: [usize; 4], [a, b, c, d]: [usize; 4]| {
            x + w <= a || a + c <= x || y + h <= b || b + d <= y
        };
        for tab in [self.tab, self.info] {
            let marks = [self.identity, self.close, tab, face]
                .into_iter()
                .chain(self.np_color)
                .collect::<Vec<_>>();
            for (i, mark) in marks.iter().enumerate() {
                ensure!(
                    marks[..i].iter().all(|other| disjoint(*other, *mark)),
                    "前衛の識別・タブ・閉じる・顔の範囲が重なっています"
                );
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransformationForms {
    pub area: [usize; 4],
    pub np_colors: [Color; 2],
}
