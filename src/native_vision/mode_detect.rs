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

#[derive(Serialize)]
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

#[derive(Serialize)]
pub struct Suggestion {
    mode: Mode,
    screen: String,
    profile: PathBuf,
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

fn panel_mode(reading: &Reading, policy: &Policy) -> Result<Mode> {
    let data = &reading.fields;
    // Unrequested skill slots deliberately have no level. Validate the
    // requested slots with the same policy as the live selection instead.
    if data["screen"] == "open_skill" {
        policy.review(&reading.checked()?, &mut Default::default())?;
        return Ok(Mode::SkillEnhance);
    }
    ensure!(!unreadable(data), "登録した画面の項目を読み取れません");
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
            Some("gift" | "gift_result"),
            Policy::Lottery {
                on_full: Some(plan),
                ..
            },
        ) if data["item"].as_str() == Some(&plan.item) => Mode::Gifts,
        (
            Some("select_gift" | "receive_gift"),
            Policy::Lottery {
                on_full: Some(plan),
                ..
            },
        ) if plan.select_gifts && data["gift"]["item"].as_str() == Some(&plan.item) => Mode::Gifts,
        (
            Some("select_gift" | "receive_gift"),
            Policy::Gifts {
                select_gifts: true,
                item,
                ..
            },
        ) if data["gift"]["item"].as_str() == Some(item) => Mode::Gifts,
        (
            Some("scroll_gifts"),
            Policy::Gifts {
                max_scrolls: 1..=100,
                ..
            },
        ) => Mode::Gifts,
        (
            Some("scroll_gifts"),
            Policy::Lottery {
                on_full: Some(plan),
                ..
            },
        ) if (1..=100).contains(&plan.max_scrolls) => Mode::Gifts,
        (Some("gift" | "gift_result"), Policy::Gifts { item, .. })
            if data["item"].as_str() == Some(item) =>
        {
            Mode::Gifts
        }
        (
            Some("redirect" | "redirect_result" | "ascend_ready" | "ascend" | "ascend_result"),
            Policy::Enhance {
                target: target @ Target::Servant { .. },
                ..
            },
        ) if data["target"] == serde_json::to_value(target)? => Mode::ServantEnhance,
        (
            Some("select_ce_base"),
            Policy::Enhance {
                target: Target::CraftEssence { id },
                ..
            },
        ) if policy.selects_ce_base() && data["base"]["item"].as_str() == Some(id) => {
            Mode::CraftEssenceEnhance
        }
        (
            Some("open_ce_materials"),
            Policy::Enhance {
                target: target @ Target::CraftEssence { .. },
                ..
            },
        ) if policy.selects_ce_base() && data["target"] == serde_json::to_value(target)? => {
            Mode::CraftEssenceEnhance
        }
        (
            Some(
                "pick_material"
                | "select_material"
                | "review_materials"
                | "advance_material_page"
                | "material_page_arrived"
                | "enhance_ready"
                | "enhance"
                | "enhance_result",
            ),
            Policy::Enhance { target, .. },
        ) if data["target"]
            .as_object()
            .or_else(|| data["selection"]["target"].as_object())
            == serde_json::to_value(target)?.as_object() =>
        {
            match target {
                Target::Servant { .. } => Mode::ServantEnhance,
                Target::Skill { .. } => Mode::SkillEnhance,
                Target::CraftEssence { .. } => Mode::CraftEssenceEnhance,
            }
        }
        _ => bail!("画面の対象が登録済みのモードと一致しません"),
    })
}

pub fn detect(
    png: Vec<u8>,
    quests: &[PathBuf],
    panels: &[PathBuf],
    root: &Path,
    support_images: bool,
) -> Result<Suggestion> {
    let image = Pixels::read(Cursor::new(&png)).context("画像を読み取れません")?;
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
        let mut vision = Vision::open()?;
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
                    "support" if support_images => Mode::SupportImageMaker,
                    "quest_menu" | "support" | "party" | "battle" | "cards" | "target"
                    | "order_change" | "win" | "bond_up" | "exp" | "exp_up" | "master_up"
                    | "loot" | "repeat" | "friend_request" | "refill" | "refill_top"
                    | "refresh_confirm" | "confirm" => Mode::Battle,
                    _ => bail!("この周回画面からはモードを提案できません"),
                };
                Ok(Some(Suggestion {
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
            let PanelSettings { policy, profile } = serde_yaml_ng::from_slice(&yaml)?;
            policy.validate_plan()?;
            let dir = path.parent().unwrap_or_else(|| Path::new("."));
            let mut reader = profile.reader(dir);
            reader.select_policy(&policy);
            reader.validate_skill_profile(&policy)?;

            reader.pin(&yaml)?;
            let reading = match reader.read(&frame.png) {
                Ok(reading) => reading,
                Err(err) if err.is::<NoPanel>() => return Ok(None),
                Err(err) => return Err(err),
            };
            Ok(Some(Suggestion {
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
