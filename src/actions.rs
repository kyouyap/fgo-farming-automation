use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(crate) mod enhancement;
mod journal;
pub mod operation;
pub use journal::{Journal, Reservation};

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub policy: Policy,
    pub observations: Vec<Pair>,
}

#[derive(Debug, Default, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResetWhen {
    #[default]
    Empty,
    PrizeClaimed,
    Never,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GiftPlan {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub select_gifts: bool,
    #[serde(default, skip_serializing_if = "zero")]
    pub max_gift_rows: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub max_scrolls: u32,
    pub item: String,
    pub max_stack: u32,
    pub max_total: u32,
}

fn zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GiftRow {
    pub row: String,
    pub item: String,
    pub quantity: u32,
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Destination {
    Ascension,
    Grail,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum Policy {
    FriendPoints {
        pool: String,
        max_draws: u32,
        max_points: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        max_summons: Option<u32>,
        #[serde(default)]
        allow_daily_free: bool,
    },
    Lottery {
        event: String,
        first_box: u32,
        #[serde(default)]
        reset_when: ResetWhen,
        max_boxes: u32,
        max_draws: u32,
        max_currency: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        on_full: Option<GiftPlan>,
    },
    Gifts {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        select_gifts: bool,
        #[serde(default, skip_serializing_if = "zero")]
        max_gift_rows: u32,
        #[serde(default, skip_serializing_if = "zero")]
        max_scrolls: u32,
        item: String,
        max_stack: u32,
        max_total: u32,
    },
    SkillUpgrade {
        servant: String,
        #[serde(deserialize_with = "deserialize_skill_goals")]
        skill_goals: BTreeMap<u8, u32>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        skip_material_shortages: bool,
        max_qp: u32,
        materials: BTreeMap<String, u32>,
    },
    Enhance {
        target: Target,
        goal: u32,
        max_qp: u32,
        #[serde(default)]
        pick_materials: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        max_pick_materials: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        ce_bomb: Option<BombPlan>,
        #[serde(skip_serializing_if = "Option::is_none")]
        redirect: Option<Destination>,
        #[serde(skip_serializing_if = "Option::is_none")]
        ascend_to: Option<u8>,
        materials: BTreeMap<String, u32>,
    },
}

fn deserialize_skill_goals<'de, D>(
    deserializer: D,
) -> std::result::Result<BTreeMap<u8, u32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error;
    // YAML can use numeric slots. The saved JSON policy uses object keys.
    #[derive(Deserialize, PartialEq, Eq, PartialOrd, Ord)]
    #[serde(untagged)]
    enum Slot {
        Number(u8),
        Label(String),
    }
    let mut goals = BTreeMap::new();
    for (slot, goal) in BTreeMap::<Slot, u32>::deserialize(deserializer)? {
        let slot = match slot {
            Slot::Number(slot) => slot,
            Slot::Label(slot) if matches!(slot.as_str(), "1" | "2" | "3") => {
                slot.as_bytes()[0] - b'0'
            }
            Slot::Label(_) => return Err(D::Error::custom("スキル枠は1〜3です")),
        };
        if goals.insert(slot, goal).is_some() {
            return Err(D::Error::custom("スキル枠が重複しています"));
        }
    }
    Ok(goals)
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    Servant { id: String },
    Skill { id: String, slot: u8 },
    CraftEssence { id: String },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub receipt: String,
    pub before: Screen,
    pub recheck: Screen,
    pub confirmed: bool,
    /// Computed from decoded result pixels only. Never supplied by YAML.
    #[serde(skip)]
    pub(crate) proof: Option<[u8; 32]>,
    #[serde(skip)]
    pub(crate) enhancement: Option<enhancement::EnhancementResult>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub item: String,
    pub quantity: u32,
    pub stock: u32,
    pub protected: bool,
    pub equipped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<MaterialCopy>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MaterialCopy {
    pub slot_id: String,
    pub level: u32,
    pub rarity: u8,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BombPlan {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub select_base: bool,
    pub rarity: u8,
    pub max_bases: u32,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BombProof {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) base_slot: Option<String>,
    pub(crate) base_rarity: u8,
    duplicate_rarity: u8,
    duplicate_level: u32,
    duplicate_id: String,
}

impl BombProof {
    pub(crate) fn matches_duplicate(&self, material: &Material) -> bool {
        material.item == self.duplicate_id
            && material.copy.as_ref().is_some_and(|copy| {
                !copy.slot_id.trim().is_empty()
                    && self
                        .base_slot
                        .as_ref()
                        .is_some_and(|base| base != &copy.slot_id)
                    && copy.level == self.duplicate_level
                    && copy.rarity == self.duplicate_rarity
            })
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Experience {
    pub(crate) remaining: u32,
    pub(crate) gain: u32,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SkillShortage {
    pub material: String,
    pub required: u32,
    pub stock: u32,
}

impl SkillShortage {
    pub(crate) fn verified(&self) -> bool {
        !self.material.trim().is_empty() && self.stock < self.required
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "screen", rename_all = "snake_case", deny_unknown_fields)]
pub enum Screen {
    OpenSkill {
        servant: String,
        slot: u8,
        levels: [Option<u32>; 3],
    },
    SkipSkillShortage {
        servant: String,
        slot: u8,
        current: u32,
        shortage: SkillShortage,
    },
    SkillMenuArrived {
        servant: String,
        levels: [Option<u32>; 3],
    },
    DailyFree {
        pool: String,
        draws: u32,
        free_slots: u32,
        free: bool,
    },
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
        #[serde(skip_serializing_if = "Option::is_none")]
        prize_claimed: Option<bool>,
    },
    LotteryFull {
        event: String,
        box_number: u32,
        gift_slots: u32,
        full: bool,
    },
    SelectGift {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        previous_gifts: Vec<GiftRow>,
        gift: GiftRow,
        free_slots: u32,
        selected_total: u32,
    },
    ReceiveGift {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        previous_gifts: Vec<GiftRow>,
        gift: GiftRow,
        free_slots: u32,
        selected_total: u32,
    },
    ScrollGifts {
        rows: Vec<GiftRow>,
        free_slots: u32,
    },
    Gift {
        row: String,
        item: String,
        quantity: u32,
        free_slots: u32,
    },
    Redirect {
        target: Target,
        current: u32,
        level_cap: u32,
        stage: u8,
        destination: Destination,
    },
    Ascend {
        target: Target,
        current: u32,
        level_cap: u32,
        stage: u8,
        next_cap: u32,
        qp: u32,
        cost: u32,
        selected_total: u32,
        selected: Vec<Material>,
    },
    SelectCeBase {
        base: CeBaseSelection,
    },
    OpenCeMaterials {
        base_slot: String,
        target: Target,
        level: u32,
        rarity: u8,
        selected_total: u32,
    },
    PickMaterial {
        target: Target,
        current: u32,
        level_cap: u32,
        selected_total: u32,
        material: Material,
    },
    SelectMaterial {
        selection: InventorySelection,
        slot: String,
        material: Material,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        projection: Option<MaterialProjection>,
    },
    ReviewMaterials {
        selection: InventorySelection,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        projection: Option<MaterialProjection>,
    },
    AdvanceMaterialPage {
        selection: InventorySelection,
        next_page: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        projection: Option<MaterialProjection>,
    },
    MaterialPageArrived {
        selection: InventorySelection,
    },
    Enhance {
        target: Target,
        current: u32,
        after: u32,
        level_cap: u32,
        qp: u32,
        cost: u32,
        #[serde(skip_serializing_if = "Option::is_none")]
        ce_bomb: Option<BombProof>,
        selected_total: u32,
        selected: Vec<Material>,
        #[serde(skip_serializing_if = "Option::is_none")]
        exp: Option<Experience>,
    },
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Staged {
    current: u32,
    level_cap: u32,
    material: Material,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CeBaseSelection {
    pub(crate) slot: String,
    pub(crate) duplicate_slot: String,
    pub(crate) item: String,
    pub(crate) level: u32,
    pub(crate) rarity: u8,
}

impl CeBaseSelection {
    fn matches_enhancement(&self, proof: &BombProof, selected: &[Material]) -> bool {
        proof.base_slot.as_ref() == Some(&self.slot)
            && selected.iter().any(|material| {
                proof.matches_duplicate(material)
                    && material.copy.as_ref().is_some_and(|copy| {
                        copy.slot_id == self.duplicate_slot
                            && copy.level == self.level
                            && copy.rarity == self.rarity
                    })
            })
    }

    pub(crate) fn matches(&self, screen: &Screen) -> bool {
        matches!(screen, Screen::OpenCeMaterials {
            base_slot, target: Target::CraftEssence { id }, level, rarity, selected_total: 0
        } if self.slot == *base_slot && self.item == *id && self.level == *level && self.rarity == *rarity)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CeBaseStage {
    pub(crate) base: CeBaseSelection,
    pub(crate) materials_open: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MaterialProjection {
    pub(crate) level: u32,
    pub(crate) qp: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct InventorySelection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) base_slot: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) page: Option<u8>,
    pub(crate) target: Target,
    pub(crate) current: u32,
    pub(crate) level_cap: u32,
    pub(crate) selected: BTreeMap<String, Material>,
}

impl InventorySelection {
    pub(crate) fn advancing(&self, page: u8) -> Result<Self> {
        ensure!(
            self.page.and_then(|p| p.checked_add(1)) == Some(page) && (2..=20).contains(&page),
            "素材一覧の移動先が不正です"
        );
        let mut next = self.clone();
        next.page = Some(page);
        Ok(next)
    }

    pub(crate) fn adding(&self, slot: &str, material: &Material) -> Result<Self> {
        ensure!(
            !slot.trim().is_empty() && !self.selected.contains_key(slot),
            "素材枠が重複しています"
        );
        let mut next = self.clone();
        next.selected.insert(slot.to_owned(), material.clone());
        Ok(next)
    }

    pub(crate) fn matches(&self, screen: &Screen) -> bool {
        match screen {
            Screen::SelectMaterial { selection, .. }
            | Screen::AdvanceMaterialPage { selection, .. }
            | Screen::MaterialPageArrived { selection }
            | Screen::ReviewMaterials { selection, .. } => self == selection,
            Screen::Enhance {
                target,
                current,
                level_cap,
                selected_total,
                selected,
                ce_bomb,
                ..
            } => {
                self.base_slot.as_ref()
                    == ce_bomb.as_ref().and_then(|proof| proof.base_slot.as_ref())
                    && self.target == *target
                    && self.current == *current
                    && self.level_cap == *level_cap
                    && *selected_total as usize == self.selected.len()
                    && selected.len() == self.selected.len()
                    && self
                        .selected
                        .values()
                        .all(|material| selected.contains(material))
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Usage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ce_base: Option<CeBaseStage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub material_inventory: Option<InventorySelection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_gift: Option<GiftRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previous_gifts: Vec<GiftRow>,
    #[serde(default, skip_serializing_if = "zero")]
    pub summons: u32,
    #[serde(default, skip_serializing_if = "zero")]
    pub scrolls: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub staged: Option<Staged>,
    #[serde(default)]
    pub daily_free: bool,
    pub count: u32,
    pub spent: u32,
    pub resets: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received: Option<u32>,
    pub level: Option<u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skill_levels: BTreeMap<u8, u32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skill_shortages: BTreeMap<u8, SkillShortage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cap: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redirected: Option<Destination>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remaining_exp: Option<u32>,
    pub materials: BTreeMap<String, u32>,
}

fn debit(total: &mut u32, amount: u32, limit: u32) -> Result<()> {
    ensure!(
        amount > 0 && amount <= limit.saturating_sub(*total),
        "数量または累積上限"
    );
    *total += amount;
    Ok(())
}

fn debit_summon(
    state: &mut Usage,
    draws: u32,
    max_draws: u32,
    max_summons: Option<u32>,
    payment: Option<(u32, u32)>,
) -> Result<()> {
    let mut count = state.count;
    let mut spent = state.spent;
    debit(&mut count, draws, max_draws)?;
    if let Some((cost, max_points)) = payment {
        debit(&mut spent, cost, max_points)?;
    }
    if let Some(maximum) = max_summons {
        ensure!(state.summons < maximum, "累積召喚操作の上限");
        state.summons += 1;
    }
    state.count = count;
    state.spent = spent;
    Ok(())
}

fn verify_materials(
    state: &mut Usage,
    id: &str,
    allow_same: bool,
    materials: &BTreeMap<String, u32>,
    selected_total: u32,
    selected: &[Material],
) -> Result<()> {
    ensure!(!selected.is_empty(), "素材がありません");
    let mut seen = std::collections::BTreeSet::new();
    ensure!(
        selected
            .iter()
            .try_fold(0u32, |sum, m| sum.checked_add(m.quantity))
            == Some(selected_total),
        "素材の選択総数が不一致です"
    );
    for m in selected {
        ensure!(
            !m.item.trim().is_empty()
                && (m.item != id || allow_same)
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
    Ok(())
}

fn at_cap(
    state: &Usage,
    target: &Target,
    shown: &Target,
    current: u32,
    cap: u32,
    stage: u8,
) -> bool {
    matches!(target,Target::Servant{id} if !id.trim().is_empty())
        && target == shown
        && current > 0
        && current == cap
        && stage <= 4
        && state.level.is_none_or(|n| n == current)
        && state.cap.is_none_or(|n| n == cap)
        && state.stage.is_none_or(|n| n == stage)
        && state.remaining_exp.is_none()
}

impl Screen {
    pub(crate) fn is_transfer(&self) -> bool {
        matches!(
            self,
            Self::OpenSkill { .. }
                | Self::SkipSkillShortage { .. }
                | Self::LotteryFull { .. }
                | Self::ScrollGifts { .. }
                | Self::SelectGift { .. }
                | Self::PickMaterial { .. }
                | Self::SelectCeBase { .. }
                | Self::OpenCeMaterials { .. }
                | Self::SelectMaterial { .. }
                | Self::ReviewMaterials { .. }
                | Self::AdvanceMaterialPage { .. }
        )
    }
}

impl Policy {
    pub(crate) fn selects_ce_base(&self) -> bool {
        matches!(self, Self::Enhance { ce_bomb: Some(plan), .. } if plan.select_base)
    }

    pub(crate) fn next_skill(&self, usage: &Usage) -> Option<(u8, u32)> {
        let Self::SkillUpgrade { skill_goals, .. } = self else {
            return None;
        };
        skill_goals
            .iter()
            .find(|(slot, goal)| {
                !usage.skill_shortages.contains_key(slot)
                    && usage
                        .skill_levels
                        .get(slot)
                        .is_none_or(|level| level < *goal)
            })
            .map(|(&slot, &goal)| (slot, goal))
    }

    pub(crate) fn validate_plan(&self) -> Result<()> {
        if let Self::SkillUpgrade {
            servant,
            skill_goals,
            max_qp,
            materials,
            ..
        } = self
        {
            ensure!(
                !servant.trim().is_empty()
                    && !skill_goals.is_empty()
                    && skill_goals
                        .iter()
                        .all(|(slot, goal)| (1..=3).contains(slot) && (2..=10).contains(goal))
                    && *max_qp > 0
                    && !materials.is_empty()
                    && materials
                        .iter()
                        .all(|(id, limit)| !id.trim().is_empty() && *limit > 0),
                "スキル強化にはサーヴァント、1〜3番の枠とLv.2〜10の目標、QPと素材の上限が必要です"
            );
        }
        if let Self::Enhance {
            target,
            pick_materials,
            max_pick_materials,
            ce_bomb: Some(plan),
            materials,
            ..
        } = self
            && plan.select_base
        {
            ensure!(
                matches!(target, Target::CraftEssence { id } if !id.trim().is_empty() && materials.get(id).is_some_and(|&max| max > 0))
                    && *pick_materials
                    && max_pick_materials.is_some()
                    && (1..=2).contains(&plan.rarity)
                    && plan.max_bases > 0,
                "ベース礼装の選択には1〜2★の概念礼装・同名素材予算・複数素材の選択上限が必要です"
            );
        }
        if let Self::Enhance {
            target,
            pick_materials,
            max_pick_materials: Some(maximum),
            ..
        } = self
        {
            ensure!(
                *pick_materials
                    && (2..=20).contains(maximum)
                    && !matches!(target, Target::Skill { .. }),
                "複数素材の選択には対象の強化・自動選択・2〜20件の上限が必要です"
            );
        }
        Ok(())
    }

    fn review_ce_base(&self, screen: &Screen, state: &mut Usage) -> Result<()> {
        let Self::Enhance {
            target: Target::CraftEssence { id },
            goal,
            max_qp,
            materials,
            ce_bomb: Some(plan),
            ..
        } = self
        else {
            bail!("ベース礼装の自動選択が無効です");
        };
        ensure!(
            plan.select_base
                && state.count < plan.max_bases
                && *goal > 1
                && state.spent < *max_qp
                && state.staged.is_none()
                && state.material_inventory.is_none()
                && state.redirected.is_none()
                && state.materials.get(id).copied().unwrap_or(0)
                    < materials.get(id).copied().unwrap_or(0),
            "ベース礼装の設定・予算・強化段階が不一致です"
        );
        match screen {
            Screen::SelectCeBase { base } => {
                ensure!(
                    state.ce_base.is_none()
                        && base.item == *id
                        && base.rarity == plan.rarity
                        && base.level == 1
                        && !base.slot.trim().is_empty()
                        && !base.duplicate_slot.trim().is_empty()
                        && base.slot != base.duplicate_slot,
                    "ベース礼装と別枠の同名・同レアリティのレベル1礼装を確認できません"
                );
                state.ce_base = Some(CeBaseStage {
                    base: base.clone(),
                    materials_open: false,
                });
            }
            Screen::OpenCeMaterials { .. } => {
                let stage = state
                    .ce_base
                    .as_mut()
                    .context("ベース礼装が選択されていません")?;
                ensure!(
                    !stage.materials_open && stage.base.matches(screen),
                    "選択したベース礼装が一致しません"
                );
                stage.materials_open = true;
            }
            _ => bail!("ベース礼装の操作が不明です"),
        }
        Ok(())
    }

    fn review_material_inventory(&self, screen: &Screen, state: &mut Usage) -> Result<()> {
        let Self::Enhance {
            target,
            goal,
            max_qp,
            pick_materials: true,
            max_pick_materials: Some(maximum),
            ce_bomb,
            materials,
            ..
        } = self
        else {
            bail!("複数素材の選択が無効です");
        };
        let (selection, projection, candidate, destination) = match screen {
            Screen::SelectMaterial {
                selection,
                slot,
                material,
                projection,
            } => (selection, projection, Some((slot, material)), None),
            Screen::ReviewMaterials {
                selection,
                projection,
            } => (selection, projection, None, None),
            Screen::AdvanceMaterialPage {
                selection,
                next_page,
                projection,
            } => (selection, projection, None, Some(*next_page)),
            _ => bail!("素材一覧の操作が不明です"),
        };
        let id = match target {
            Target::Servant { id } | Target::CraftEssence { id } => id,
            _ => bail!("スキルに素材の自動選択は使えません"),
        };
        ensure!(
            (2..=20).contains(maximum)
                && !id.trim().is_empty()
                && *target == selection.target
                && selection.current > 0
                && selection.current < *goal
                && selection.current < selection.level_cap
                && state.redirected.is_none()
                && state.staged.is_none()
                && state.spent < *max_qp
                && state.cap.is_none_or(|cap| cap == selection.level_cap)
                && state.material_inventory.as_ref().map_or(
                    selection.selected.is_empty() && selection.page.is_none_or(|n| n == 1),
                    |saved| saved == selection
                ),
            "素材一覧の選択内容・対象・上限が一致しません"
        );
        if let Some(projection) = projection {
            ensure!(
                projection.level >= selection.current,
                "強化予定のレベルが不一致です"
            );
            if candidate.is_some() || destination.is_some() {
                ensure!(
                    projection.level < *goal
                        && projection.level < selection.level_cap
                        && state
                            .spent
                            .checked_add(projection.qp)
                            .is_some_and(|qp| qp < *max_qp),
                    "選択中の素材で目標レベルまたはQPの上限に達しています"
                );
            }
        }
        let next = if let Some((slot, material)) = candidate {
            selection.adding(slot, material)?
        } else if let Some(page) = destination {
            ensure!(
                ce_bomb.is_none() && selection.selected.len() < *maximum as usize,
                "素材一覧の移動が許可されていません"
            );
            selection.advancing(page)?
        } else {
            selection.clone()
        };
        if self.selects_ce_base() {
            let stage = state
                .ce_base
                .as_ref()
                .context("ベース礼装が選択されていません")?;
            let base = &stage.base;
            ensure!(
                stage.materials_open && selection.base_slot.as_ref() == Some(&base.slot),
                "素材一覧のベース礼装が一致しません"
            );
            ensure!(
                next.selected.iter().all(|(slot, material)| {
                    let duplicate = *slot == base.duplicate_slot;
                    *slot != base.slot
                        && duplicate == (material.item == *id)
                        && material.copy.as_ref().is_some_and(|copy| {
                            copy.slot_id == *slot
                                && (!duplicate
                                    || (copy.level == base.level && copy.rarity == base.rarity))
                        })
                }),
                "素材枠・同名素材のレベル・レアリティが一致しません"
            );
        } else {
            ensure!(selection.base_slot.is_none(), "未登録のベース礼装です");
        }
        ensure!(
            next.selected.len() <= *maximum as usize
                && next
                    .selected
                    .values()
                    .all(|material| material.quantity == 1),
            "素材の選択上限または数量が不正です"
        );
        let selected = next.selected.values().cloned().collect::<Vec<_>>();
        if let Some(plan) = ce_bomb {
            let duplicate = selected.iter().any(|m| m.item == *id && m.stock >= 2);
            ensure!(
                matches!(target, Target::CraftEssence { .. })
                    && state.count < plan.max_bases
                    && selection.current == 1
                    && selected.iter().all(|m| m.item != *id || m.stock >= 2)
                    && (duplicate || (candidate.is_some() && selected.len() < *maximum as usize)),
                "経験値礼装の同名素材または作成上限が不一致です"
            );
        } else {
            ensure!(
                state.level.is_none_or(|level| level == selection.current),
                "強化前のレベルが不一致です"
            );
        }
        if destination.is_none() || !selected.is_empty() {
            verify_materials(
                &mut state.clone(),
                id,
                ce_bomb.is_some(),
                materials,
                selected.len() as u32,
                &selected,
            )?;
        }
        state.material_inventory = Some(next);
        Ok(())
    }

    pub(crate) fn blocked_material_review(
        &self,
        reserved: &Usage,
        before: &Screen,
        arrival: &Screen,
    ) -> bool {
        let (
            Self::Enhance { goal, max_qp, .. },
            Screen::ReviewMaterials { selection, .. },
            Screen::Enhance {
                after,
                level_cap,
                qp,
                cost,
                ce_bomb,
                selected,
                ..
            },
        ) = (self, before, arrival)
        else {
            return false;
        };
        if reserved.material_inventory.as_ref() != Some(selection) || !selection.matches(arrival) {
            return false;
        }
        if self.selects_ce_base()
            && !matches!((&reserved.ce_base, ce_bomb),
            (Some(stage), Some(proof)) if stage.materials_open && stage.base.matches_enhancement(proof, selected))
        {
            return false;
        }
        after > goal
            || after > level_cap
            || cost > qp
            || reserved
                .spent
                .checked_add(*cost)
                .is_none_or(|total| total > *max_qp)
    }

    pub(crate) fn selects_gifts(&self) -> bool {
        match self {
            Self::Gifts { select_gifts, .. } => *select_gifts,
            Self::Lottery {
                on_full: Some(plan),
                ..
            } => plan.select_gifts,
            _ => false,
        }
    }

    pub(crate) fn gift_rows(&self) -> u32 {
        match self {
            Self::Gifts { max_gift_rows, .. } => *max_gift_rows,
            Self::Lottery {
                on_full: Some(plan),
                ..
            } => plan.max_gift_rows,
            _ => 0,
        }
        .max(1)
    }

    fn review_gift_checkbox(&self, screen: &Screen, state: &mut Usage) -> Result<()> {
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
        ensure!(self.selects_gifts(), "チェック式の受取が無効です");
        let (item, stack, total, used) = match self {
            Self::Gifts {
                item,
                max_stack,
                max_total,
                ..
            } => (item, *max_stack, *max_total, &mut state.count),
            Self::Lottery {
                on_full: Some(plan),
                ..
            } => (
                &plan.item,
                plan.max_stack,
                plan.max_total,
                state
                    .received
                    .as_mut()
                    .context("満杯画面からの移動が未確認です")?,
            ),
            _ => bail!("チェック式の受取が無効です"),
        };
        let selecting = matches!(screen, Screen::SelectGift { .. });
        let rows = previous.iter().chain(std::iter::once(gift));
        let expected = rows.clone().take(previous.len() + usize::from(!selecting));
        ensure!(
            self.gift_rows() <= 99
                && previous.len() < self.gift_rows() as usize
                && !item.trim().is_empty()
                && selected as usize == expected.clone().count()
                && expected.eq(state.previous_gifts.iter().chain(&state.selected_gift))
                && (state.previous_gifts.is_empty() || state.selected_gift.is_some()),
            "受取行と予約の順序・件数が一致しません"
        );
        let mut seen = std::collections::BTreeSet::new();
        let mut sum = 0;
        for row in rows {
            ensure!(
                !row.row.trim().is_empty()
                    && seen.insert(&row.row)
                    && row.item == *item
                    && row.quantity <= stack,
                "受取対象・個数・重複"
            );
            debit(
                &mut sum,
                row.quantity,
                slots.min(total.saturating_sub(*used)),
            )?;
        }
        if selecting {
            if let Some(prior) = state.selected_gift.replace(gift.clone()) {
                state.previous_gifts.push(prior);
            }
        } else {
            debit(used, sum, total)?;
            state.selected_gift = None;
            state.previous_gifts.clear();
        }
        Ok(())
    }

    pub(crate) fn review(&self, screen: &Screen, state: &mut Usage) -> Result<()> {
        self.validate_plan()?;
        ensure!(
            state.received.is_none()
                || matches!(
                    screen,
                    Screen::Gift { .. }
                        | Screen::ScrollGifts { .. }
                        | Screen::SelectGift { .. }
                        | Screen::ReceiveGift { .. }
                ),
            "受取に移行した後は抽選・箱切替に戻れません"
        );
        if matches!(
            screen,
            Screen::SelectCeBase { .. } | Screen::OpenCeMaterials { .. }
        ) {
            return self.review_ce_base(screen, state);
        }
        if self.selects_ce_base() {
            ensure!(
                matches!(
                    screen,
                    Screen::SelectMaterial { .. }
                        | Screen::ReviewMaterials { .. }
                        | Screen::Enhance { .. }
                ),
                "ベース礼装を先に照合してください"
            );
        }
        if matches!(
            screen,
            Screen::SelectMaterial { .. }
                | Screen::ReviewMaterials { .. }
                | Screen::AdvanceMaterialPage { .. }
        ) {
            return self.review_material_inventory(screen, state);
        }
        if let Some(selection) = &state.material_inventory {
            ensure!(
                matches!(screen, Screen::Enhance { .. }) && selection.matches(screen),
                "素材一覧の選択記録と強化画面が不一致です"
            );
        }
        if let Self::Enhance {
            pick_materials: true,
            max_pick_materials,
            ..
        } = self
            && matches!(screen, Screen::Enhance { .. })
        {
            ensure!(
                if max_pick_materials.is_some() {
                    state.material_inventory.is_some()
                } else {
                    state.staged.is_some()
                },
                "素材の選択記録がありません"
            );
        }
        if let Some(stage) = &state.staged {
            ensure!(
                matches!(screen,Screen::Enhance{current,level_cap,selected,..}
                if *current==stage.current && *level_cap==stage.level_cap && selected.as_slice()==std::slice::from_ref(&stage.material)),
                "選択した素材と強化画面の素材・レベルが不一致です"
            );
        }
        if matches!(
            screen,
            Screen::SelectGift { .. } | Screen::ReceiveGift { .. }
        ) {
            return self.review_gift_checkbox(screen, state);
        }
        ensure!(
            state.selected_gift.is_none() && state.previous_gifts.is_empty(),
            "選択した行の受取を照合してください"
        );
        ensure!(
            !self.selects_gifts() || !matches!(screen, Screen::Gift { .. }),
            "チェック欄と選択済みの受取ボタンが必要です"
        );
        if let Screen::ScrollGifts { rows, free_slots } = screen {
            let (item, stack, total, max, received) = match self {
                Self::Gifts {
                    item,
                    max_stack,
                    max_total,
                    max_scrolls,
                    ..
                } => (item, *max_stack, *max_total, *max_scrolls, state.count),
                Self::Lottery {
                    on_full: Some(g), ..
                } => (
                    &g.item,
                    g.max_stack,
                    g.max_total,
                    g.max_scrolls,
                    state
                        .received
                        .ok_or_else(|| anyhow::anyhow!("満杯画面からの移動が未確認です"))?,
                ),
                _ => anyhow::bail!("受取一覧の移動が許可されていません"),
            };
            let limit = stack.min(total.saturating_sub(received)).min(*free_slots);
            let mut seen = std::collections::BTreeSet::new();
            ensure!(
                !item.trim().is_empty()
                    && limit > 0
                    && (1..=100).contains(&max)
                    && rows.len() >= 2
                    && rows.iter().all(|r| !r.row.trim().is_empty()
                        && seen.insert(&r.row)
                        && !r.item.trim().is_empty()
                        && r.quantity > 0
                        && (&r.item != item || r.quantity > limit)),
                "受取対象・空き枠・移動条件が不正です"
            );
            return debit(&mut state.scrolls, 1, max);
        }
        match (self, screen) {
            (
                Self::Enhance {
                    pick_materials: true,
                    max_pick_materials: None,
                    target,
                    goal,
                    max_qp,
                    materials,
                    ce_bomb,
                    ..
                },
                Screen::PickMaterial {
                    target: shown,
                    current,
                    level_cap,
                    selected_total: 0,
                    material,
                },
            ) => {
                let id = match target {
                    Target::Servant { id } | Target::CraftEssence { id } => id,
                    _ => bail!("スキルに素材の自動選択は使えません"),
                };
                ensure!(
                    !id.trim().is_empty()
                        && target == shown
                        && state.redirected.is_none()
                        && *current > 0
                        && current < goal
                        && current < level_cap
                        && state.spent < *max_qp
                        && state.cap.is_none_or(|v| v == *level_cap)
                        && material.quantity == 1
                        && match ce_bomb {
                            None => state.level.is_none_or(|v| v == *current),
                            Some(plan) =>
                                matches!(target, Target::CraftEssence { .. })
                                    && state.count < plan.max_bases
                                    && *current == 1
                                    && material.item == *id
                                    && material.stock >= 2,
                        },
                    "素材選択の対象・上限・個数が不一致です"
                );
                verify_materials(
                    &mut state.clone(),
                    id,
                    ce_bomb.is_some(),
                    materials,
                    1,
                    std::slice::from_ref(material),
                )?;
                state.staged = Some(Staged {
                    current: *current,
                    level_cap: *level_cap,
                    material: material.clone(),
                });
            }
            (
                Self::Lottery {
                    event,
                    first_box,
                    max_boxes,
                    max_draws,
                    max_currency,
                    on_full: Some(plan),
                    ..
                },
                Screen::LotteryFull {
                    event: shown,
                    box_number,
                    gift_slots: 0,
                    full: true,
                },
            ) => {
                ensure!(
                    !event.trim().is_empty()
                        && event == shown
                        && *first_box > 0
                        && state.resets < *max_boxes
                        && first_box.checked_add(state.resets) == Some(*box_number)
                        && state.count < *max_draws
                        && state.spent < *max_currency
                        && !plan.item.trim().is_empty()
                        && plan.max_stack > 0
                        && plan.max_total > 0,
                    "プレゼント満杯時の条件または対象箱が不一致です"
                );
                state.received = Some(0);
            }
            (
                Self::Lottery {
                    on_full: Some(plan),
                    ..
                },
                Screen::Gift {
                    row,
                    item,
                    quantity,
                    free_slots,
                },
            ) => {
                let total = state
                    .received
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("満杯画面からの移動が未確認です"))?;
                ensure!(
                    !row.trim().is_empty()
                        && !item.trim().is_empty()
                        && item == &plan.item
                        && *quantity <= plan.max_stack
                        && quantity <= free_slots,
                    "受取対象・個数・空き枠"
                );
                debit(total, *quantity, plan.max_total)?;
            }
            (
                Self::FriendPoints {
                    pool,
                    max_draws,
                    max_summons,
                    allow_daily_free: true,
                    ..
                },
                Screen::DailyFree {
                    pool: shown,
                    draws,
                    free_slots,
                    free: true,
                },
            ) => {
                ensure!(
                    !pool.trim().is_empty()
                        && pool == shown
                        && !state.daily_free
                        && draws <= free_slots,
                    "無料召喚の対象・空き枠・利用回数"
                );
                debit_summon(state, *draws, *max_draws, *max_summons, None)?;
                state.daily_free = true;
            }
            (
                Self::FriendPoints {
                    pool,
                    max_draws,
                    max_points,
                    max_summons,
                    ..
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
                debit_summon(
                    state,
                    *draws,
                    *max_draws,
                    *max_summons,
                    Some((*cost, *max_points)),
                )?;
            }
            (
                Self::Lottery {
                    event,
                    first_box,
                    max_boxes,
                    max_draws,
                    max_currency,
                    ..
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
                    reset_when,
                    ..
                },
                Screen::Reset {
                    event: shown,
                    box_number,
                    remaining,
                    prize_claimed,
                    reset_available: true,
                },
            ) => {
                ensure!(
                    match reset_when {
                        ResetWhen::Never => false,
                        ResetWhen::Empty => *remaining == 0 && *prize_claimed != Some(false),
                        ResetWhen::PrizeClaimed => *prize_claimed == Some(true),
                    },
                    "箱切替条件を満たしていません"
                );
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
                    ..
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
                    redirect: Some(redirect),
                    ce_bomb: None,
                    ..
                },
                Screen::Redirect {
                    target: shown,
                    current,
                    level_cap,
                    stage,
                    destination,
                },
            ) => {
                ensure!(
                    at_cap(state, target, shown, *current, *level_cap, *stage)
                        && current <= goal
                        && state.redirected.is_none()
                        && redirect == destination
                        && match destination {
                            Destination::Ascension => *stage < 4,
                            Destination::Grail => *stage == 4,
                        },
                    "遷移先または再臨段階が不一致です"
                );
                state.redirected = Some(*destination);
                state.level = Some(*current);
                state.stage = Some(*stage);
                state.cap = Some(*level_cap);
            }
            (
                Self::Enhance {
                    target,
                    goal,
                    ascend_to: Some(limit),
                    max_qp,
                    materials,
                    ce_bomb: None,
                    ..
                },
                Screen::Ascend {
                    target: shown,
                    current,
                    level_cap,
                    stage,
                    next_cap,
                    qp,
                    cost,
                    selected_total,
                    selected,
                },
            ) => {
                ensure!(
                    at_cap(state, target, shown, *current, *level_cap, *stage)
                        && state.redirected != Some(Destination::Grail)
                        && current < goal
                        && stage < limit
                        && *limit <= 4
                        && next_cap > level_cap
                        && *next_cap <= 90
                        && cost <= qp,
                    "再臨の対象・段階・上限・QPが不一致です"
                );
                let Target::Servant { id } = target else {
                    bail!("再臨対象が不正です")
                };
                debit(&mut state.spent, *cost, *max_qp)?;
                verify_materials(state, id, false, materials, *selected_total, selected)?;
                state.stage = Some(*stage + 1);
                state.level = Some(*current);
                state.cap = Some(*next_cap);
                state.redirected = None;
            }
            (
                Self::SkillUpgrade {
                    servant,
                    skill_goals,
                    max_qp,
                    ..
                },
                Screen::OpenSkill {
                    servant: shown,
                    slot,
                    levels,
                },
            ) => {
                ensure!(
                    servant == shown && skill_goals.contains_key(slot) && state.spent < *max_qp,
                    "スキルの対象またはQP上限が不一致です"
                );
                let mut observed = state.skill_levels.clone();
                let mut next = None;
                for (index, reading) in levels.iter().enumerate() {
                    let id = index as u8 + 1;
                    let Some(&goal) = skill_goals.get(&id) else {
                        ensure!(reading.is_none(), "指定外のスキルです");
                        continue;
                    };
                    let Some(level @ 1..=10) = *reading else {
                        bail!("スキルレベルを判定できません")
                    };
                    ensure!(
                        observed.get(&id).is_none_or(|&n| n == level),
                        "前回記録したスキルレベルと異なります"
                    );
                    if level >= goal {
                        observed.insert(id, level);
                    } else if next.is_none() && !state.skill_shortages.contains_key(&id) {
                        observed.insert(id, level);
                        next = Some(id);
                    }
                }
                ensure!(next == Some(*slot), "目標レベルまたは選択順が不一致です");
                state.skill_levels = observed;
            }
            (
                Self::SkillUpgrade {
                    servant,
                    skip_material_shortages,
                    max_qp,
                    ..
                },
                Screen::SkipSkillShortage {
                    servant: shown,
                    slot,
                    current,
                    shortage,
                },
            ) => {
                ensure!(*skip_material_shortages, "素材不足時のスキップが無効です");
                let (next, goal) = self
                    .next_skill(state)
                    .context("処理対象のスキル枠がありません")?;
                ensure!(
                    servant == shown
                        && *slot == next
                        && (1..goal).contains(current)
                        && state
                            .skill_levels
                            .get(slot)
                            .is_none_or(|last| last == current),
                    "素材不足画面のサーヴァント・枠・現在レベルが不一致です"
                );
                ensure!(state.spent < *max_qp, "スキル強化のQP上限に達しました");
                ensure!(
                    shortage.verified(),
                    "素材の必要数と在庫から不足を確認できません"
                );
                state.skill_levels.insert(*slot, *current);
                state.skill_shortages.insert(*slot, shortage.clone());
            }
            (
                Self::SkillUpgrade {
                    servant,
                    max_qp,
                    materials,
                    ..
                },
                Screen::Enhance {
                    target: Target::Skill { id, slot },
                    current,
                    after,
                    level_cap: 10,
                    qp,
                    cost,
                    ce_bomb: None,
                    selected_total,
                    selected,
                    exp: None,
                },
            ) => {
                let (next, goal) = self
                    .next_skill(state)
                    .context("スキル強化の目標に到達済みです")?;
                ensure!(
                    id == servant && *slot == next,
                    "サーヴァントまたは次のスキル枠が不一致です"
                );
                ensure!(
                    *current > 0
                        && current < &goal
                        && *after == *current + 1
                        && state
                            .skill_levels
                            .get(slot)
                            .is_none_or(|last| last == current),
                    "スキル枠の現在値・目標・強化後レベルが不一致です"
                );
                ensure!(*cost <= *qp, "スキル強化のQPが不足しています");
                debit(&mut state.spent, *cost, *max_qp)?;
                verify_materials(state, servant, false, materials, *selected_total, selected)?;
                state.skill_levels.insert(*slot, *after);
            }
            (
                Self::Enhance {
                    target,
                    goal,
                    max_qp,
                    ce_bomb,
                    materials,
                    ..
                },
                Screen::Enhance {
                    target: shown,
                    current,
                    after,
                    level_cap,
                    qp,
                    cost,
                    ce_bomb: observed_bomb,
                    selected_total,
                    selected,
                    exp,
                },
            ) => {
                ensure!(
                    target == shown
                        && state.redirected.is_none()
                        && state.cap.is_none_or(|cap| cap == *level_cap)
                        && *current > 0
                        && current < goal
                        && current < level_cap
                        && current <= after
                        && after <= goal
                        && after <= level_cap
                        && (ce_bomb.is_some() || state.level.is_none_or(|last| last == *current)),
                    "強化対象またはレベル"
                );
                if self.selects_ce_base() {
                    let stage = state
                        .ce_base
                        .as_ref()
                        .context("ベース礼装が選択されていません")?;
                    let proof = observed_bomb
                        .as_ref()
                        .context("同名素材の証拠がありません")?;
                    ensure!(
                        stage.materials_open && stage.base.matches_enhancement(proof, selected),
                        "強化前に選んだベース礼装と同名素材の実物が一致しません"
                    );
                }
                state.staged = None;
                state.material_inventory = None;
                state.ce_base = None;
                let remaining = match exp {
                    Some(progress) => {
                        ensure!(
                            !matches!(target, Target::Skill { .. })
                                && progress.remaining > 0
                                && progress.gain > 0
                                && state
                                    .remaining_exp
                                    .is_none_or(|last| last == progress.remaining)
                                && (progress.gain < progress.remaining) == (current == after),
                            "強化の経験値が不一致"
                        );
                        (current == after).then(|| progress.remaining - progress.gain)
                    }
                    None => {
                        ensure!(
                            current < after && state.remaining_exp.is_none(),
                            "強化の進捗が不明"
                        );
                        None
                    }
                };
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
                match (ce_bomb, observed_bomb) {
                    (None, None) => {}
                    (Some(plan), Some(proof)) => {
                        ensure!(
                            matches!(target, Target::CraftEssence { .. })
                                && (1..=2).contains(&plan.rarity)
                                && proof.base_rarity == plan.rarity
                                && proof.duplicate_rarity == plan.rarity
                                && proof.duplicate_level == 1
                                && proof.duplicate_id == *id
                                && *current == 1
                                && after == goal
                                && *after > 1
                                && selected
                                    .iter()
                                    .any(|m| m.item == *id && m.quantity == 1 && m.stock >= 2),
                            "経験値礼装の種類・星・同名素材・目標レベルが不一致です"
                        );
                        debit(&mut state.count, 1, plan.max_bases)?;
                    }
                    _ => bail!("経験値礼装の設定と画面が一致しません"),
                }
                debit(&mut state.spent, *cost, *max_qp)?;
                verify_materials(
                    state,
                    id,
                    ce_bomb.is_some(),
                    materials,
                    *selected_total,
                    selected,
                )?;
                state.level = Some(*after);
                state.remaining_exp = remaining;
            }
            _ => bail!("画面不明または許可されていない操作"),
        }
        Ok(())
    }
}

pub fn replay(review: &Review) -> Result<Usage> {
    Journal::memory(&review.policy)?.replay(review)
}

#[cfg(test)]
mod tests;
