use crate::{
    config::{Action, Chain, Quest},
    native_vision::skill_choices,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};
#[derive(Deserialize)]
struct Index {
    #[serde(default)]
    player_aliases: HashMap<String, String>,
    friend_template_height: Option<std::num::NonZeroU32>,
    #[serde(default)]
    servants: HashMap<String, Vec<String>>,
    #[serde(default)]
    ces: HashMap<String, u32>,
    parties: HashMap<String, String>,
    #[serde(default)]
    party_templates: HashMap<String, String>,
}
#[derive(Clone, Serialize, Debug, Default)]
pub struct Catalog {
    #[serde(skip)]
    pub server: crate::config::GameServer,
    pub player_aliases: HashMap<String, String>,
    pub friend_template_height: Option<std::num::NonZeroU32>,
    pub name: Option<String>,
    pub candidates: std::collections::BTreeMap<String, Vec<String>>,
    #[serde(skip)]
    pub variants: std::collections::BTreeMap<String, Catalog>,
    #[serde(skip)]
    pub planned_skills: std::collections::BTreeSet<u8>,
    #[serde(skip)]
    pub cast_actors: std::collections::BTreeSet<String>,
    #[serde(skip)]
    pub spam: BTreeMap<String, crate::config::MemberSpam>,
    pub battle_party: Option<PathBuf>,
    pub battle_templates: Option<PathBuf>,
    pub nps: Vec<String>,
    pub ce: Option<u32>,
    pub route_ces: BTreeMap<String, u32>,
    pub preferred_ces: BTreeMap<String, u32>,
    #[serde(skip)]
    pub equipped_ces: BTreeSet<u32>,
    #[serde(skip)]
    pub fga_friends: bool,
    pub reward_ce: Option<u32>,
    pub read_details: bool,
    #[serde(skip)]
    pub registration: Option<std::sync::Arc<crate::native_vision::support::Registration>>,
    #[serde(skip)]
    pub class_tab: Option<crate::config::SupportClass>,
    pub also_check_all: bool,
    pub early_refresh: bool,
    pub keep_unmatched_supports: bool,
    pub mirrored: bool,
    #[serde(skip)]
    pub similarity: crate::config::Similarity,
    pub require_max_ascended: bool,
    #[serde(skip)]
    pub track_bond_ce_effect: bool,
    pub mirror_canvas: Option<crate::config::MirrorCanvas>,
    #[serde(skip)]
    pub servant_details: Option<crate::config::ServantDetails>,
    #[serde(skip)]
    pub support_card_badges: Option<std::sync::Arc<crate::native_vision::SupportCardBadges>>,
    #[serde(skip)]
    pub track_card_owners: bool,
    #[serde(skip)]
    pub use_card_owner_templates: bool,
    #[serde(skip)]
    pub track_servant_priority: bool,
    #[serde(skip)]
    pub track_card_affinities: bool,
    #[serde(skip)]
    pub natural_ap_wait: bool,
    #[serde(skip)]
    pub track_np_colors: bool,
    #[serde(skip)]
    pub transformation_forms: BTreeMap<u8, std::sync::Arc<crate::native_vision::details::Forms>>,
    pub loot: Option<crate::config::LootPolicy>,
    #[serde(skip)]
    pub flow: std::sync::Arc<crate::native_vision::flow::Reader>,
    #[serde(skip)]
    pub spell: Option<std::sync::Arc<crate::native_vision::command_spell::Reader>>,
    #[serde(skip)]
    pub party_selection: Option<std::sync::Arc<crate::native_vision::party_selection::Reader>>,
    #[serde(skip)]
    pub skill_choice_dialogs: std::sync::Arc<skill_choices::Reader>,
    #[serde(skip)]
    pub battle_choice_dialogs: Option<std::sync::Arc<skill_choices::Reader>>,
    pub min_level: Option<u32>,
    pub party: PathBuf,
    pub templates: PathBuf,
    pub digest: String,
}
pub fn resolve(q: &Quest, root: &Path) -> Result<Catalog> {
    resolve_in(q, &q.server.registration(root), None, false)
}
fn template_dir(q: &Quest, root: &Path, mapping: &HashMap<String, String>) -> Result<PathBuf> {
    Ok(if let Some(folder) = mapping.get(&q.party) {
        ensure!(
            Path::new(folder)
                .file_name()
                .is_some_and(|n| n == folder.as_str()),
            "編成手本は直下のディレクトリ名を指定してください"
        );
        root.join(folder)
    } else {
        root.join("templates")
    })
}

/// A registration preview may be the user's first step, before any party,
/// friend, CE, or servant identity has been registered. Never use for inputs.
pub(crate) fn registration_templates(q: &Quest, root: &Path) -> Result<PathBuf> {
    #[derive(Default, Deserialize)]
    struct Folders {
        #[serde(default)]
        party_templates: HashMap<String, String>,
    }
    let root = q.server.registration(root);
    let folders: Folders = match fs::read(root.join("catalog.json")) {
        Ok(raw) => serde_json::from_slice(&raw)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Folders::default(),
        Err(e) => return Err(e.into()),
    };
    template_dir(q, &root, &folders.party_templates)
}

pub(crate) fn for_registration(q: &Quest, root: &Path) -> Result<Catalog> {
    let templates = registration_templates(q, root)?;
    let flow = std::sync::Arc::new(crate::native_vision::flow::Reader::open(
        &templates, &q.flow,
    )?);
    Ok(Catalog {
        server: q.server,
        mirrored: q.mirrored,
        mirror_canvas: q.mirror_canvas,
        similarity: q.similarity,
        templates,
        flow,
        ..Default::default()
    })
}

fn resolve_in(
    q: &Quest,
    root: &Path,
    copy_to: Option<&Path>,
    repeat_only: bool,
) -> Result<Catalog> {
    let index = root.join("catalog.json");
    let raw =
        fs::read(&index).with_context(|| format!("登録情報が必要です {}", index.display()))?;
    let idx: Index = serde_json::from_slice(&raw)?;
    // A repeat-only branch never passes through the party screen.
    let party = if q.turns.is_empty() || repeat_only {
        PathBuf::new()
    } else {
        root.join(idx.parties.get(&q.party).context("未登録の編成 parties")?)
    };
    let nps = match &q.support.servant {
        None => vec![],
        Some(n) => idx
            .servants
            .get(n)
            .filter(|a| !a.is_empty() && a.iter().all(|s| !s.trim().is_empty()))
            .context("未登録のサーヴァント・宝具 servants")?
            .clone(),
    };
    let lookup_ce = |n: &String| {
        idx.ces
            .get(n)
            .copied()
            .with_context(|| format!("未登録の礼装 ces {n}"))
    };
    let mut route_ces = BTreeMap::new();
    for name in q
        .support
        .routes
        .iter()
        .filter_map(|route| route.mlb_ce.as_ref())
    {
        route_ces.insert(name.clone(), lookup_ce(name)?);
    }
    ensure!(
        route_ces
            .values()
            .copied()
            .collect::<std::collections::HashSet<_>>()
            .len()
            == route_ces.len(),
        "分岐ごとの礼装名に同じ礼装IDが登録されています"
    );
    let ce = if route_ces.len() == 1 {
        route_ces.pop_first().map(|(_, id)| id)
    } else {
        q.support.ce.as_ref().map(lookup_ce).transpose()?
    };
    for alias in q
        .support
        .routes
        .iter()
        .filter_map(|r| r.player_alias.as_ref())
    {
        ensure!(
            idx.player_aliases.values().any(|a| a == alias),
            "未登録のフレンド別名 {alias}"
        );
    }
    let reward_ce = q.support.reward_ce.as_ref().map(lookup_ce).transpose()?;
    let preferred_ces = q
        .support
        .preferred_ces
        .iter()
        .chain(
            q.support
                .routes
                .iter()
                .flat_map(|route| &route.preferred_ces),
        )
        .map(|candidate| Ok((candidate.ce.clone(), lookup_ce(&candidate.ce)?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let mut preferred_ids = std::collections::HashSet::new();
    ensure!(
        preferred_ces
            .values()
            .all(|&id| id > 0 && preferred_ids.insert(id)),
        "preferred_ces の礼装IDは正の整数で、礼装名ごとに異なる必要があります"
    );
    let fga = q.support.fga_preferred.as_ref();
    let fga_servants = fga.map_or(&[][..], |p| p.servants.as_slice());
    let fga_friend_names = fga
        .filter(|_| q.support.friends_only)
        .map_or(&[][..], |p| p.friend_names.as_slice());
    let equipped_ces = fga
        .into_iter()
        .flat_map(|p| &p.equipped_ces)
        .map(lookup_ce)
        .collect::<Result<BTreeSet<_>>>()?;
    ensure!(
        !equipped_ces.contains(&0),
        "equipped_ces の礼装IDは正の整数です"
    );
    let templates = template_dir(q, root, &idx.party_templates)?;
    let automatic_target = q
        .automatic_casts()
        .flat_map(|casts| &casts.skills)
        .any(|rule| rule.skill.target.is_some())
        || q.spam
            .values()
            .any(|member| member.skills.iter().any(|rule| rule.target.is_some()));
    let skill_choice_dialogs = std::sync::Arc::new(skill_choices::Reader::open(
        &templates,
        &q.skill_choice_dialogs,
        q.turns.iter().flat_map(|t| &t.actions),
        automatic_target,
    )?);
    let mut hash = Sha256::new();
    hash.update(raw);
    let mut files = Vec::new();
    if !party.as_os_str().is_empty() {
        files.push(party.clone());
    }
    if templates.is_dir() {
        for item in fs::read_dir(&templates)? {
            let p = item?.path();
            if p.is_file() {
                files.push(p)
            }
        }
    }
    // Registering a tab must not invalidate unrelated ongoing quests.
    for tab in q.support.class_tab.into_iter().chain(
        q.support
            .also_check_all
            .then_some(crate::config::SupportClass::All),
    ) {
        for on in [true, false] {
            let path = templates.join(format!("{}.png", tab.mark(on)));
            if path.is_file() {
                files.push(path);
            }
        }
    }
    files.sort();
    files.dedup();
    for p in files {
        let bytes = fs::read(&p).with_context(|| p.display().to_string())?;
        ensure!(!bytes.is_empty(), "empty {}", p.display());
        hash.update(p.as_os_str().as_encoded_bytes());
        if let Some(dir) = copy_to {
            if p == party {
                fs::write(dir.join("party.png"), &bytes)?;
            }
            if p.starts_with(templates.join("class-tabs")) {
                let base = dir.join("templates/class-tabs");
                fs::create_dir_all(&base)?;
                fs::write(base.join(p.file_name().context("class tab")?), &bytes)?;
            } else if p.parent() == Some(templates.as_path()) {
                fs::write(
                    dir.join("templates")
                        .join(p.file_name().context("template name")?),
                    &bytes,
                )?;
            }
        }
        hash.update(Sha256::digest(bytes));
    }
    let mut candidates = std::collections::BTreeMap::new();
    let mut variants = std::collections::BTreeMap::new();
    for i in 0..q.support.routes.len() {
        if let Some(variant) = q.battle_variant(i) {
            if variants.contains_key(&variant.party) {
                let prev: &Catalog = &variants[&variant.party];
                ensure!(
                    prev.name == variant.support.servant
                        && prev.party.as_os_str().is_empty() == q.support.routes[i].repeat_only,
                    "同じ編成のサーヴァントが一致しません"
                );
                continue;
            }
            let subdir = copy_to.map(|parent| parent.join(format!("variant-{i}")));
            if let Some(dir) = &subdir {
                fs::create_dir_all(dir.join("templates"))?;
            }
            let mut sub = resolve_in(
                &variant,
                root,
                subdir.as_deref(),
                q.support.routes[i].repeat_only,
            )?;
            let name = sub.name.clone().context("分岐サーヴァント未指定")?;
            candidates.insert(name, sub.nps.clone());
            hash.update(&sub.digest);
            if let Some(dir) = subdir {
                sub.templates = dir.join("templates");
                if !q.support.routes[i].repeat_only {
                    sub.party = dir.join("party.png");
                }
            }
            // A party may serve several routes with different skill sequences.
            let all_actions = || {
                q.support
                    .routes
                    .iter()
                    .filter(|r| r.party.as_ref() == Some(&variant.party))
                    .filter_map(|r| r.actions.as_ref())
                    .flatten()
                    .chain(q.turns.iter().skip(1).flat_map(|turn| &turn.actions))
            };
            sub.skill_choice_dialogs = std::sync::Arc::new(skill_choices::Reader::open(
                &sub.templates,
                &q.skill_choice_dialogs,
                all_actions(),
                automatic_target,
            )?);
            sub.cast_actors.extend(
                all_actions()
                    .filter_map(Action::after_actor)
                    .map(str::to_owned),
            );
            sub.planned_skills = all_actions()
                .filter_map(Action::servant_skill_key)
                .chain(
                    q.automatic_casts()
                        .flat_map(|auto| &auto.skills)
                        .map(|rule| rule.skill.key()),
                )
                .collect();
            variants.insert(variant.party, sub);
        }
    }
    let registration =
        if q.support.images.is_empty() && fga_servants.is_empty() && fga_friend_names.is_empty() {
            None
        } else {
            Some(std::sync::Arc::new(
                crate::native_vision::support::Registration::load(
                    root,
                    q.server,
                    &q.support.images,
                    fga_servants,
                    fga_friend_names,
                    &mut hash,
                )?,
            ))
        };
    let flow_root = copy_to.map_or_else(|| templates.clone(), |dir| dir.join("templates"));
    let track_card_owners = q.detail_scan().is_some() || q.uses_card_owner_policy();
    let support_card_badges = (track_card_owners && !q.treat_support_like_own_servant)
        .then(|| crate::native_vision::SupportCardBadges::open(&flow_root).map(std::sync::Arc::new))
        .transpose()?;
    let track_card_affinities = q.uses_card_affinity();
    if track_card_affinities {
        crate::native_vision::AffinityMarkers::open(&flow_root)?;
    }
    let flow = std::sync::Arc::new(crate::native_vision::flow::Reader::open(
        &flow_root, &q.flow,
    )?);
    let party_selection = q
        .party_selection
        .map(|slot| {
            crate::native_vision::party_selection::Reader::open(&flow_root, slot)
                .map(std::sync::Arc::new)
        })
        .transpose()?;
    Ok(Catalog {
        server: q.server,
        similarity: q.similarity,
        party_selection,
        registration,
        flow,
        spell: q
            .command_spell
            .as_ref()
            .map(|p| {
                crate::native_vision::command_spell::Reader::open(&flow_root, p)
                    .map(std::sync::Arc::new)
            })
            .transpose()?,
        skill_choice_dialogs,
        battle_choice_dialogs: None,
        candidates,
        variants,
        planned_skills: Default::default(),
        cast_actors: q.cast_actors(),
        spam: q.spam.clone(),
        battle_party: None,
        battle_templates: None,
        player_aliases: if q.support.routes.is_empty() {
            HashMap::new()
        } else {
            idx.player_aliases
        },
        friend_template_height: idx.friend_template_height,
        name: q.support.servant.clone(),
        nps,
        ce,
        route_ces,
        preferred_ces,
        equipped_ces,
        fga_friends: q.fga_friend_badges(),
        reward_ce,
        mirrored: q.mirrored,
        require_max_ascended: q.support.max_ascended,
        track_bond_ce_effect: q.support.bond_ce_effect.is_some()
            || q.support
                .routes
                .iter()
                .any(|route| route.bond_ce_effect.is_some()),
        mirror_canvas: q.mirror_canvas,
        natural_ap_wait: q.natural_ap_wait_secs.is_some(),
        servant_details: q.detail_scan().cloned(),
        support_card_badges,
        track_card_owners,
        use_card_owner_templates: q.detail_scan().is_none() && q.requires_card_owner_templates(),
        track_servant_priority: q.uses_servant_priority(),
        track_card_affinities,
        transformation_forms: q
            .transformation_forms
            .iter()
            .filter(|&(&slot, _)| q.uses_form(slot))
            .map(|(&slot, spec)| {
                Ok((
                    slot,
                    std::sync::Arc::new(crate::native_vision::details::Forms::open(
                        &flow_root, slot, spec,
                    )?),
                ))
            })
            .collect::<Result<_>>()?,
        track_np_colors: q.detail_scan().is_some_and(|d| d.np_color.is_some())
            || q.similarity.checks_np_type()
            || !q.transformation_forms.is_empty()
            || q.card_chains().any(|chain| *chain != Chain::Brave),
        loot: q.loot.clone(),
        min_level: {
            let route_min = (q.support.mode != crate::config::SupportMode::First
                && q.support.fallback != Some(crate::config::SupportFallback::First))
            .then(|| q.support.routes.iter().map(|r| r.min_level).min())
            .flatten()
            .filter(|&level| level > 1);
            match (q.support.min_level, route_min) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            }
        },
        class_tab: q.support.class_tab,
        also_check_all: q.support.also_check_all,
        early_refresh: q.support.swipes_per_update.is_some(),
        keep_unmatched_supports: q.support.mode == crate::config::SupportMode::First
            || q.support.fallback == Some(crate::config::SupportFallback::First),
        read_details: !q.support.routes.is_empty()
            || q.support.grand
            || q.support.min_level.is_some()
            || q.support.min_np_level.is_some()
            || q.support.min_class_score.is_some(),
        party,
        templates,
        digest: format!("{:x}", hash.finalize()),
    })
}
impl Catalog {
    pub fn select_battle(&mut self, party: &str) -> Result<()> {
        if !self.variants.is_empty() {
            let sub = self.variants.get(party).context("戦闘手本が未登録です")?;
            self.planned_skills = sub.planned_skills.clone();
            self.cast_actors.clone_from(&sub.cast_actors);
            self.transformation_forms
                .clone_from(&sub.transformation_forms);
            self.battle_party = Some(sub.party.clone());
            self.party_selection.clone_from(&sub.party_selection);
            self.battle_templates = Some(sub.templates.clone());
            self.battle_choice_dialogs = Some(sub.skill_choice_dialogs.clone());
            self.support_card_badges
                .clone_from(&sub.support_card_badges);
        }
        Ok(())
    }
    pub fn pin(&self, q: &Quest, root: &Path) -> Result<(Self, tempfile::TempDir)> {
        let dir = tempfile::Builder::new()
            .prefix("session-")
            .tempdir_in(root)?;
        fs::create_dir(dir.path().join("templates"))?;
        let mut frozen = resolve_in(q, &q.server.registration(root), Some(dir.path()), false)?;
        ensure!(frozen.digest == self.digest, "手本が変更されています");
        frozen.templates = dir.path().join("templates");
        frozen.party = dir.path().join("party.png");
        Ok((frozen, dir))
    }
    pub fn summary(&self, q: &Quest) -> String {
        format!(
            "{} / {:?} / apples [{}]",
            q.quest,
            q.runs,
            q.apples
                .iter()
                .map(|a| format!("{:?}={}", a.kind, a.limit))
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

impl Catalog {
    /// Check only the assets required for this particular quest.
    pub fn preflight(&self, q: &Quest) -> Result<()> {
        for i in 0..q.support.routes.len() {
            if let Some(variant) = q.battle_variant(i) {
                let sub = self
                    .variants
                    .get(&variant.party)
                    .context("分岐の編成が未登録です")?;
                ensure!(
                    fs::read(self.templates.join("preview.json"))?
                        == fs::read(sub.templates.join("preview.json"))?,
                    "分岐の画面補正が異なります"
                );
                sub.preflight(&variant)?;
            }
        }
        if let Some(spec) = q.detail_scan() {
            crate::native_vision::details::Reader::open(&self.templates, spec)?;
        } else if q.requires_card_owner_templates() || q.uses_servant_priority() {
            crate::native_vision::OwnerTemplates::open(&self.templates, q.uses_servant_priority())?;
        }
        use crate::config::Action;
        let mut files = std::collections::BTreeSet::new();
        if !self.party.as_os_str().is_empty() {
            files.insert(self.party.clone());
        }
        if q.server.local_language() {
            for asset in crate::native_vision::classic::local_assets() {
                files.insert(q.server.localized(&self.templates, asset));
            }
        }
        let mut add = |name: &str| {
            files.insert(self.templates.join(format!("{name}.png")));
        };
        for tab in q.support.class_tab.into_iter().chain(
            q.support
                .also_check_all
                .then_some(crate::config::SupportClass::All),
        ) {
            add(&tab.mark(true));
            add(&tab.mark(false));
        }
        if q.mirrored {
            ensure!(
                self.templates.join("preview.json").is_file(),
                "ミラーリングの位置設定がありません"
            );
            for icon in [
                "support",
                "party",
                "start",
                "cards",
                "hud",
                "turn-1",
                "attack",
                "master",
                "menu",
                "master-cooldown",
            ] {
                add(&format!("preview-{icon}"));
            }
            for turn in &q.turns {
                add(&format!("preview-wave-{}", turn.wave));
            }
            if q.support.max_refreshes > 0 {
                for icon in ["refresh", "refresh-dialog", "refresh-yes"] {
                    add(&format!("preview-{icon}"));
                }
            }
        }
        if q.support.friends_only {
            add("friend");
        }
        for id in [self.ce, self.reward_ce]
            .into_iter()
            .flatten()
            .chain(self.route_ces.values().copied())
        {
            ensure!(id > 0, "礼装IDは正の整数です");
            add(&format!("ce-{id}"));
        }
        add("selected-1");
        add("selected-2");
        if let Some(loot) = &q.loot {
            if !loot.templates.is_empty() || loot.complete_grid() {
                add("loot-layout");
            }
            if loot.complete_grid() {
                add("loot-footer");
                add("loot-qp");
            }
            if loot.five_star_ce {
                add("loot-ce-label");
                add("loot-ce-stars");
            }
            for (key, quantities) in &loot.templates {
                if loot.complete_grid() {
                    add(&format!("loot-{key}-icon"));
                }
                for quantity in quantities {
                    let kind = if loot.complete_grid() {
                        "quantity-"
                    } else {
                        ""
                    };
                    add(&format!("loot-{key}-{kind}{quantity}"));
                }
            }
        }
        let add_enemy = |add: &mut dyn FnMut(&str), slot: u8| {
            for n in 1..=3 {
                add(&format!("preview-enemy-{n}"));
            }
            add("preview-right-label");
            if slot != 3 {
                add(&format!("preview-target-{slot}"));
            }
        };
        let check_target = |target: Option<u8>| -> Result<()> {
            if q.mirrored
                && let Some(slot) = target
            {
                ensure!(
                    matches!(q.skill_choice_dialogs.get("single-target"),
                    Some(crate::config::SkillChoiceDialog::Targets{targets,..}) if targets.contains_key(&slot)),
                    "skill_choice_dialogs.single-target に対象の前衛{slot}を登録してください"
                );
            }
            Ok(())
        };
        let add_skill = |add: &mut dyn FnMut(&str), skill: &crate::config::Skill| {
            let key = skill.key();
            add(&format!("ready-{key}"));
            add(&format!("spent-{key}"));
            if skill.target.is_some() && !q.mirrored {
                add("target");
            }
            check_target(skill.target)
        };
        for action in q.turns.iter().flat_map(|t| &t.actions) {
            match action {
                Action::Skill { skill } | Action::Transform { transform: skill } => {
                    add_skill(&mut add, skill)?
                }
                Action::SkillChoice { skill_choice } => {
                    let key = skill_choice.key();
                    add(&format!("ready-{key}"));
                    add(&format!("spent-{key}"));
                }
                Action::MasterSkill { master_skill: m } => {
                    add(&format!("master-ready-{}", m.slot));
                    add(&format!("master-spent-{}", m.slot));
                    check_target(m.target)?;
                    if m.target.is_some() && !q.mirrored {
                        add("target");
                    }
                }
                Action::EnemyTarget { enemy_target } if q.mirrored => {
                    add_enemy(&mut add, *enemy_target);
                }
                Action::AutoTarget { .. } => {
                    // The initially selected enemy may be outside the priority list.
                    for slot in 1..=3 {
                        add_enemy(&mut add, slot);
                    }
                    add("preview-danger");
                    add("preview-servant");
                }
                Action::EnemyTarget { .. } => {}
                Action::CommandSpell { .. } => {}
                Action::Np { np } => add(&format!("np-{np}")),
            }
        }
        for (&slot, spec) in &q.transformation_forms {
            if !q.uses_form(slot) {
                continue;
            }
            ensure!(
                self.transformation_forms.contains_key(&slot),
                "変身の手本がありません"
            );
            for color in spec.np_colors {
                add(&format!(
                    "np-{slot}-{}",
                    format!("{color:?}").to_ascii_lowercase()
                ));
            }
        }
        if q.similarity.checks_np_type() {
            let mut registered = false;
            for slot in 1..=3 {
                for color in ["arts", "buster", "quick"] {
                    let name = format!("np-{slot}-{color}");
                    if self.templates.join(format!("{name}.png")).is_file() {
                        add(&name);
                        registered = true;
                    }
                }
            }
            ensure!(
                registered,
                "similarity.np_card_type: 宝具色の手本 np-N-arts/buster/quick.png が必要です"
            );
        }
        if q.shuffle.is_some() {
            add("master-ready-3");
            add("master-spent-3");
            add("preview-card-back");
        }
        if q.auto_choose_target
            || q.automatic_casts()
                .flat_map(crate::config::AutoCasts::conditions)
                .any(|when| when.priority_enemy)
            || q.spam.values().any(|member| {
                member
                    .skills
                    .iter()
                    .any(|rule| matches!(rule.mode, crate::config::SpamMode::Danger))
                    || member
                        .np
                        .as_ref()
                        .is_some_and(|rule| matches!(rule.mode, crate::config::SpamMode::Danger))
            })
        {
            for slot in 1..=3 {
                add_enemy(&mut add, slot);
            }
            add("preview-danger");
            add("preview-servant");
        }
        for auto in q.automatic_casts() {
            for rule in &auto.skills {
                add_skill(&mut add, &rule.skill)?;
                if let Some(slot) = rule.if_enemy_target {
                    add_enemy(&mut add, slot);
                }
            }
            for rule in &auto.nps {
                add(&format!("np-{}", rule.np));
                if let Some(slot) = rule.if_enemy_target {
                    add_enemy(&mut add, slot);
                }
            }
        }
        for (actor, member) in &q.spam {
            for rule in &member.skills {
                add(&format!("spam-{actor}-ready-{}", rule.slot));
                add(&format!("spam-{actor}-spent-{}", rule.slot));
                if matches!(rule.target, Some(crate::config::SpamTarget::Side(_))) {
                    ensure!(
                        matches!(
                            q.skill_choice_dialogs.get(crate::config::TWO_ALLY_DIALOG),
                            Some(crate::config::SkillChoiceDialog::TwoTargets { .. })
                        ),
                        "spam の左右指定には skill_choice_dialogs.single-target-two が必要です"
                    );
                } else {
                    for front in 1..=3 {
                        check_target(rule.target.and_then(|target| target.fixed_slot(front)))?;
                    }
                }
            }
            if member.np.is_some() {
                add(&format!("spam-{actor}-np"));
            }
        }
        if q.mirrored && q.apples.iter().any(|a| a.limit > 0) {
            ensure!(
                q.ap_cost.is_some_and(|cost| cost > 0),
                "AP消費量の指定が必要です"
            );
            for icon in [
                "refill-top",
                "refill-list",
                "refill-bottom",
                "fruit-dialog",
                "fruit-amount",
            ] {
                add(&format!("preview-{icon}"));
            }
        }
        if q.natural_ap_wait_secs.is_some() {
            for icon in [
                "refill-top",
                "refill-list",
                "refill-bottom",
                "refill-close",
                "repeat",
                "repeat-button",
            ] {
                add(&format!("preview-{icon}"));
            }
        }
        let mut keys = std::collections::BTreeSet::new();
        if q.mirrored && q.apples.iter().any(|a| a.limit > 0) {
            // The lower list verifies the AP shortage even for upper-page items.
            for key in ["bronze", "silver"] {
                keys.insert(key.to_owned());
                add(&format!("item-{key}"));
            }
        }
        for apple in q.apples.iter().filter(|a| a.limit > 0) {
            let key = format!("{:?}", apple.kind).to_lowercase();
            if q.mirrored {
                add(&format!("preview-kind-{key}"));
                // Keep previously registered slider profiles valid, but never
                // accept a partial compact-dialog registration.
                let compact_gold = ["preview-gold-compact-title", "preview-gold-compact-decide"];
                if apple.kind == crate::config::Fruit::Gold
                    && compact_gold.iter().any(|name| {
                        self.templates.join(format!("{name}.png")).exists()
                            || self.templates.join(format!("{name}-2x.png")).exists()
                    })
                {
                    for name in compact_gold {
                        add(name);
                    }
                }
            }
            add(&format!("item-{key}"));
            add(&format!("confirm-{key}-one"));
            add("confirm-ok");
            keys.insert(key);
        }
        let mut invalid = Vec::new();
        if self.track_bond_ce_effect
            && let Err(error) = crate::native_vision::validate_bond_effect_template(&self.templates)
        {
            invalid.push(format!("{error:#}"));
        }
        for &id in self.preferred_ces.values().chain(&self.equipped_ces) {
            if let Err(error) = crate::native_vision::validate_ce_template(&self.templates, id) {
                invalid.push(format!("ce-{id}.png ({error:#})"));
            }
        }

        for actor in q.cast_actors() {
            if let Err(error) = crate::native_vision::validate_cast_actor(&self.templates, &actor) {
                invalid.push(format!("{error:#}"));
            }
        }
        for file in files {
            let check = if q.mirrored {
                crate::native_vision::validate_mirrored_template(&file)
            } else {
                crate::native_vision::validate_template(&file)
            };
            if let Err(error) = check {
                invalid.push(format!("{} ({error:#})", file.display()));
            }
        }
        if !keys.is_empty() {
            let path = self.templates.join("counts.json");
            let boxes: serde_json::Value = fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default();
            keys.insert("ap".into());
            for key in keys {
                if !crate::preflight::valid_box(&boxes[&key])
                    || (q.mirrored
                        && !crate::native_vision::valid_refill_region(
                            &key,
                            serde_json::from_value(boxes[&key].clone())?,
                        ))
                {
                    invalid.push(format!("{} ({key})", path.display()));
                }
            }
        }
        ensure!(
            invalid.is_empty(),
            "手本の不足または不正。README の画像登録手順を確認してください\n{}",
            invalid.join("\n")
        );
        Ok(())
    }
}
