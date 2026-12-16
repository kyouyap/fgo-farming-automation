use super::{
    Pixels, live,
    panel::{NoPanel, Profile, Reading},
};
use crate::{
    actions::{Policy, Screen, Target},
    catalog, config,
    vision::{Frame, Vision},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
};

#[derive(Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Battle,
    SupportImageMaker,
    FriendPoints,
    Lottery,
    Gifts,
    ServantEnhance,
    SkillEnhance,
    CraftEssenceEnhance,
}

#[derive(Serialize, PartialEq, Eq)]
pub struct Suggestion {
    mode: Mode,
    screen: String,
    profile: PathBuf,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    recognition_only: bool,
}

#[derive(Deserialize)]
struct PanelSettings {
    policy: Policy,
    profile: Profile,
}

fn unreadable(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Object(fields) => fields.values().any(unreadable),
        Value::Array(items) => items.iter().any(unreadable),
        _ => false,
    }
}

// Mode detection recognizes eligible profiles only. The action path must
// verify the exact selected copy against the journal before spending.
fn recognizes_target(policy: &Policy, shown: &Target) -> bool {
    match (policy, shown) {
        (
            Policy::Enhance {
                target: Target::CraftEssence { id },
                ce_bomb: Some(plan),
                ..
            },
            Target::CraftEssence { id: visible },
        ) if plan.select_base => plan.ids(id).contains(visible),
        (Policy::Enhance { target, .. }, _) => target == shown,
        _ => false,
    }
}

fn panel_mode(reading: &Reading, policy: &Policy) -> Result<Mode> {
    let data = &reading.fields;
    // Unrequested skill slots deliberately have no level. Validate the
    // requested slots with the same policy as the live selection instead.
    if data["screen"] == "open_skill" {
        policy.review(&reading.checked()?, &mut Default::default())?;
        return Ok(Mode::SkillEnhance);
    }
    ensure!(!unreadable(data), "登録した画面の項目を読み取れません");
    if data["screen"] == "choose_embers" {
        ensure!(
            matches!(
                (policy, reading.checked()?),
                (Policy::Enhance { target, ember_selection: Some(_), .. }, Screen::ChooseEmbers { choice })
                    if choice.belongs_to(target)
            ),
            "種火選択の対象が設定と一致しません"
        );
        return Ok(Mode::ServantEnhance);
    }
    if let Some(plan) = policy.gift_plan() {
        let registered = |item: &Value| item.as_str().is_some_and(|item| plan.contains(item));
        let is_gift = match data["screen"].as_str() {
            Some("gift") => registered(&data["item"]),
            Some("gift_result") => {
                registered(&data["item"])
                    || data["rows"].as_array().is_some_and(|rows| {
                        !rows.is_empty() && rows.iter().all(|row| registered(&row["item"]))
                    })
            }
            Some("select_gift" | "receive_gift") => {
                plan.select_gifts && registered(&data["gift"]["item"])
            }
            Some("scroll_gifts") => (1..=100).contains(&plan.max_scrolls),
            _ => false,
        };
        if is_gift {
            return Ok(Mode::Gifts);
        }
    }
    Ok(match (data["screen"].as_str(), policy) {
        (
            Some("skip_skill_shortage"),
            Policy::SkillUpgrade {
                servant,
                skill_goals,
                skip_material_shortages: true,
                ..
            },
        ) if matches!(reading.checked(), Ok(Screen::SkipSkillShortage {
            servant: ref id, slot, current, shortage,
        }) if id == servant && skill_goals.get(&slot).is_some_and(|&goal| (1..goal).contains(&current))
            && shortage.verified()) =>
        {
            Mode::SkillEnhance
        }
        (
            Some("enhance_ready" | "enhance" | "enhance_result"),
            Policy::SkillUpgrade {
                servant,
                skill_goals,
                ..
            },
        ) if matches!(serde_json::from_value::<Target>(data["target"].clone()), Ok(Target::Skill{id,slot}) if id==*servant && skill_goals.contains_key(&slot)) => {
            Mode::SkillEnhance
        }
        (
            Some(
                "friend_points_home"
                | "friend_points"
                | "friend_points_result"
                | "daily_free_home"
                | "daily_free"
                | "daily_free_result",
            ),
            Policy::FriendPoints { pool, .. },
        ) if data["pool"].as_str() == Some(pool) => Mode::FriendPoints,
        (
            Some(
                "lottery_full" | "lottery_ready" | "lottery" | "lottery_result" | "reset_ready"
                | "reset" | "reset_result",
            ),
            Policy::Lottery { event, .. },
        ) if data["event"].as_str() == Some(event) => Mode::Lottery,
        (
            Some("redirect" | "redirect_result" | "ascend_ready" | "ascend" | "ascend_result"),
            Policy::Enhance {
                target: target @ Target::Servant { .. },
                ..
            },
        ) if data["target"] == serde_json::to_value(target)? => Mode::ServantEnhance,
        (Some("select_ce_base"), _)
            if policy.selects_ce_base()
                && data["base"]["item"].as_str().is_some_and(|id| {
                    recognizes_target(policy, &Target::CraftEssence { id: id.to_owned() })
                }) =>
        {
            Mode::CraftEssenceEnhance
        }
        (Some("open_ce_materials"), _)
            if policy.selects_ce_base()
                && serde_json::from_value::<Target>(data["target"].clone())
                    .is_ok_and(|shown| recognizes_target(policy, &shown)) =>
        {
            Mode::CraftEssenceEnhance
        }
        (
            Some(
                "material_list"
                | "pick_material"
                | "select_material"
                | "review_materials"
                | "advance_material_page"
                | "material_page_arrived"
                | "ember_ready"
                | "enhance_ready"
                | "enhance"
                | "enhance_result",
            ),
            Policy::Enhance { target, .. },
        ) => {
            ensure!(
                data["screen"] != "ember_ready" || policy.uses_ember_selection(),
                "種火の自動選択が許可されていません"
            );
            if data["screen"] == "material_list" {
                let current = data["current"].as_u64().context("現在レベルが不明です")?;
                let cap = data["level_cap"].as_u64().context("レベル上限が不明です")?;
                ensure!(
                    matches!(
                        policy,
                        Policy::Enhance {
                            pick_materials: true,
                            ..
                        }
                    ) && (1..cap).contains(&current)
                        && data["selected_total"].as_u64().is_some()
                        && (!policy.selects_ce_base()
                            || data["base_slot"]
                                .as_str()
                                .is_some_and(|s| !s.trim().is_empty())),
                    "素材一覧の対象または選択状態が不明です"
                );
            }
            let shown = data.get("target").unwrap_or(&data["selection"]["target"]);
            let observed: Target =
                serde_json::from_value(shown.clone()).context("画面の対象が不明です")?;
            ensure!(
                recognizes_target(policy, &observed)
                    && data["selection"]
                        .get("target")
                        .is_none_or(|nested| nested == shown),
                "画面の対象が登録済みのモードと一致しません"
            );
            match target {
                Target::Servant { .. } => Mode::ServantEnhance,
                Target::Skill { .. } => Mode::SkillEnhance,
                Target::CraftEssence { .. } => Mode::CraftEssenceEnhance,
            }
        }
        _ => bail!("画面の対象が登録済みのモードと一致しません"),
    })
}

/// A suggestion is never an authorization. Keep captures in memory and do
/// not open a journal, even if a registered panel normally reserves a debit.
pub fn detect_live(
    quests: &[PathBuf],
    panels: &[PathBuf],
    support_images: bool,
) -> Result<Suggestion> {
    stable_live(Default::default(), |frame, root| {
        classify(
            frame.png,
            quests,
            panels,
            root,
            support_images,
            Some(frame.geometry.pixels),
        )
    })
}

/// Release only normalized crops of complete rows, never a full mirror screenshot.
pub fn live_support_preview(
    path: &Path,
) -> Result<(config::GameServer, Vec<Vec<super::support::CropMatch>>)> {
    let yaml = fs::read_to_string(path)?;
    let quest = config::parse(&yaml)?;
    let catalog = catalog::for_registration(&quest, Path::new(".local"))?;
    let rows = stable_live(quest.server, |frame, root| {
        let mut vision = Vision::for_snapshot(Default::default())?;
        let observation = vision.observe(&frame, &catalog)?;
        ensure!(
            observation.screen == "support"
                && !observation.screen_overlap
                && !observation.support_empty,
            "サポート一覧を確認できません"
        );
        ensure!(fs::read_to_string(path)? == yaml, "周回設定が変わりました");
        super::support::preview_frame(&frame.png, root, &catalog)
    })?;
    Ok((quest.server, rows))
}

pub(super) fn stable_live<T: PartialEq>(
    server: config::GameServer,
    read: impl Fn(Frame, &Path) -> Result<T>,
) -> Result<T> {
    let root = Path::new(".local");
    crate::preflight::dependencies(root, server)?;
    let mut mirror = crate::mirror::Mirror::open(false)?;
    let first = mirror.capture()?;
    let geometry = first.geometry.clone();
    let id = first.id;
    let mode = read(first, root)?;
    let fresh = mirror.capture()?;
    ensure!(
        id < fresh.id && geometry == fresh.geometry,
        "読み取り中にミラーリングの位置や倍率が変わりました"
    );
    let again = read(fresh, root)?;
    ensure!(
        mode == again,
        "読み取り中に画面または設定の候補が変わりました"
    );
    Ok(again)
}

pub fn detect(
    png: Vec<u8>,
    quests: &[PathBuf],
    panels: &[PathBuf],
    root: &Path,
    support_images: bool,
) -> Result<Suggestion> {
    classify(png, quests, panels, root, support_images, None)
}

fn classify(
    png: Vec<u8>,
    quests: &[PathBuf],
    panels: &[PathBuf],
    root: &Path,
    support_images: bool,
    expected_size: Option<[u32; 2]>,
) -> Result<Suggestion> {
    let image = Pixels::read(Cursor::new(&png)).context("画像を読み取れません")?;
    ensure!(
        expected_size.is_none_or(|s| s.map(|n| n as usize) == [image.width, image.height]),
        "取得画像とウィンドウの寸法が一致しません"
    );
    ensure!(
        image.width > image.height,
        "横向きの画面画像を指定してください"
    );
    let mirrored = live::mirrored_dimensions(image.width, image.height);
    let standard = live::normal_view(&image).is_ok();
    let frame = Frame {
        id: 1,
        png,
        ..Default::default()
    };
    let mut matches = Vec::new();
    if !quests.is_empty() {
        let mut vision = Vision::for_snapshot(Default::default())?;
        for path in quests {
            let found = (|| {
                let quest = config::parse(&fs::read_to_string(path)?)?;
                let fits = match quest.mirror_canvas {
                    Some(canvas) => canvas
                        .resolve([image.width as u32, image.height as u32])
                        .is_ok(),
                    None if quest.mirrored => mirrored,
                    None => standard,
                };
                if !fits {
                    return Ok(None);
                }
                let catalog = catalog::resolve(&quest, root)?;
                let observation = vision.observe(&frame, &catalog)?;
                ensure!(
                    !observation.screen_overlap && observation.screen != "flow_uncertain",
                    "複数の画面の目印が重なっているか、画面を照合できません"
                );
                let mode = match observation.screen.as_str() {
                    "unknown" => return Ok(None),
                    "support" if support_images && !observation.support_empty => {
                        Mode::SupportImageMaker
                    }
                    "quest_menu" | "support" | "party" | "battle" | "cards" | "target"
                    | "order_change" | "win" | "bond_up" | "exp" | "exp_up" | "master_up"
                    | "loot" | "repeat" | "friend_request" | "refill" | "refill_top"
                    | "refresh_confirm" | "confirm" => Mode::Battle,
                    _ => bail!("この周回画面からはモードを提案できません"),
                };
                Ok(Some(Suggestion {
                    recognition_only: false,
                    mode,
                    screen: observation.screen,
                    profile: path.clone(),
                }))
            })()
            .with_context(|| format!("周回設定 {}", path.display()))?;
            matches.extend(found);
        }
    }
    for path in panels {
        let found = (|| {
            let yaml = fs::read(path)?;
            let document: serde_yaml_ng::Value = serde_yaml_ng::from_slice(&yaml)?;
            let recognition_only = document.get("job").is_none();
            let (policy, profile) = if recognition_only {
                // Preserve read-only profiles used by the PNG inspection CLI.
                let PanelSettings { policy, profile } = serde_yaml_ng::from_slice(&yaml)?;
                policy.validate_plan()?;
                (policy, profile)
            } else {
                ensure!(
                    document["job"].as_str().is_some(),
                    "job名は文字列で指定してください"
                );
                crate::actions::operation::parse_detection_task(&yaml)?
            };
            let dir = path.parent().unwrap_or_else(|| Path::new("."));
            let mut reader = profile.reader(dir);
            reader.select_policy(&policy);
            reader.validate_skill_profile(&policy)?;
            // A legacy job can be bound to a profile with refund advance.
            // Only the operation path can decide whether the job is new;
            // the shared reader always suppresses advance for such receipts.

            reader.pin(&yaml)?;
            let reading = match reader.read_for_mode(&frame.png) {
                Ok(reading) => reading,
                Err(err) if err.is::<NoPanel>() => return Ok(None),
                Err(err) => return Err(err),
            };
            Ok(Some(Suggestion {
                recognition_only,
                mode: panel_mode(&reading, &policy)?,
                screen: reading.fields["screen"]
                    .as_str()
                    .context("画面名が不明です")?
                    .to_owned(),
                profile: path.clone(),
            }))
        })()
        .with_context(|| format!("周回外の設定 {}", path.display()))?;
        matches.extend(found);
    }
    match matches.len() {
        0 => bail!("登録済みの画面に一致しません"),
        1 => Ok(matches.remove(0)),
        _ => bail!("複数の設定に一致しました"),
    }
}
