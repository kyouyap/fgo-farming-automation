mod animation;
pub(crate) mod classic;
mod combat;
pub mod command_spell;
mod controls;
pub mod flow;
mod layout;
mod live;
mod loot;
pub(crate) use loot::material::candidates as material_candidates;
pub(crate) use loot::material_key;
pub mod mode_detect;
mod order_change;
pub mod panel;
pub mod party_selection;
mod rows;
pub mod skill_choices;
mod stage;
pub use stage::{SAME as STAGE_SAME, StageChange, StageCounter};
#[cfg(test)]
pub(crate) mod opening_fixture;
pub(crate) use rows::{validate_bond_effect_template, validate_ce_template};
mod text;
pub(crate) use live::{Analysis, AnchorCheck, CalibratedLoot, LiveReader};
mod cards;
pub(crate) use cards::AffinityMarkers;
pub(crate) mod details;
mod faces;
use crate::{config::Fruit, vision::CaptureOrigins};
pub use faces::SupportCardBadges;
pub(crate) use faces::{OwnerTemplates, validate_cast_actor};
use std::collections::HashMap;
mod ocr;
mod pixels;
mod refill_row;
pub(crate) use pixels::{crop_png, recording_rgb, validate_template};
pub mod support;

use anyhow::{Context, Result, ensure};
use pixels::{Match, Pixels, Rect, Template};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::Path;

#[derive(Debug, Default, Serialize)]
pub struct Recognition {
    pub screen: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order_change: Option<crate::vision::OrderChangeSelection>,
    pub cards: Option<[Option<crate::config::Color>; 5]>,
    pub nps: Option<Vec<u8>>,
    pub picks: Option<u8>,
    pub wave: Option<u32>,
    pub turn: Option<u32>,
    pub ap: Option<u32>,
    pub ap_cap: Option<u32>,
    pub after_ap: Option<u32>,
    pub quantity: Option<u32>,
    pub quantity_max: Option<u32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub compact_gold: bool,
    pub selected: Option<Fruit>,
    pub bronze_required: Option<u32>,
    pub confirm_at: Option<[f64; 2]>,
    pub stock: HashMap<Fruit, u32>,
    pub items: HashMap<Fruit, [f64; 2]>,
}

fn recognize_order_change(game: &Pixels) -> Option<Recognition> {
    Some(Recognition {
        screen: "order_change",
        order_change: order_change::read(game)?,
        ..Default::default()
    })
}

#[derive(Deserialize)]
struct Calibration {
    battle: Option<CaptureOrigins>,
    size: [usize; 2],
    viewport: [usize; 4],
}

struct Anchor {
    label: &'static str,
    area: Rect,
    threshold: f64,
}

const fn anchor(label: &'static str, x: usize, y: usize, w: usize, h: usize) -> Anchor {
    Anchor {
        label,
        area: Rect(x, y, w, h),
        threshold: 0.96,
    }
}

const SUPPORT: Anchor = anchor("preview-support", 487, 0, 210, 48);
const PARTY: Anchor = anchor("preview-party", 487, 0, 210, 48);
const HUD: Anchor = anchor("preview-hud", 446, 0, 148, 67);
const ATTACK: Anchor = Anchor {
    threshold: 0.82,
    ..anchor("preview-attack", 543, 286, 160, 86)
};
const CARDS: Anchor = anchor("preview-cards", 606, 333, 112, 48);
const WAVE: Anchor = Anchor {
    threshold: 0.985,
    ..anchor("preview-wave-", 501, 0, 85, 30)
};
const TURN: Anchor = Anchor {
    threshold: 0.985,
    ..anchor("preview-turn-", 501, 35, 85, 32)
};
const REFRESH: Anchor = anchor("preview-refresh-dialog", 146, 145, 399, 79);
const REFRESH_YES: Anchor = anchor("preview-refresh-yes", 348, 274, 196, 64);
const REPEAT: Anchor = anchor("preview-repeat", 167, 39, 343, 44);
const REPEAT_BUTTON: Anchor = anchor("preview-repeat-button", 348, 290, 182, 64);
const LOOT: Anchor = anchor("preview-loot", 27, 0, 183, 51);
const NEXT: Anchor = anchor("preview-result-next", 515, 317, 170, 60);
const RESULT: Anchor = anchor("preview-result-title", 209, 0, 245, 55);
const EXP: Anchor = anchor("preview-result-exp", 306, 74, 205, 72);
const BOND_UP: Anchor = anchor("preview-bond-up", 313, 39, 378, 83);
const WIN: Anchor = Anchor {
    threshold: 0.90,
    ..anchor("upstream-jp-bond", 38, 82, 175, 40)
};
const CONFIRM_BUTTON: Anchor = anchor("confirm-ok", 370, 294, 148, 43);
// Spending dialogs use a fixed identity threshold, not stage-counter tuning.
const COMPACT_GOLD_MIN_SCORE: f64 = 0.985;
const COMPACT_GOLD_TITLE: Anchor = Anchor {
    threshold: COMPACT_GOLD_MIN_SCORE,
    ..anchor("preview-gold-compact-title", 198, 89, 280, 54)
};
const COMPACT_GOLD_DECIDE: Anchor = Anchor {
    threshold: COMPACT_GOLD_MIN_SCORE,
    ..anchor("preview-gold-compact-decide", 358, 280, 184, 52)
};
const CONFIRM_KINDS: [(Anchor, Fruit, &str); 5] = [
    (
        anchor("preview-kind-bronze", 145, 53, 192, 80),
        Fruit::Bronze,
        "赤銅",
    ),
    (
        anchor("preview-kind-silver", 145, 53, 192, 80),
        Fruit::Silver,
        "白銀",
    ),
    (
        anchor("preview-kind-blue", 145, 53, 192, 80),
        Fruit::Blue,
        "青銅",
    ),
    (
        anchor("preview-kind-gold", 145, 53, 192, 80),
        Fruit::Gold,
        "黄金",
    ),
    (
        anchor("preview-kind-quartz", 145, 53, 192, 80),
        Fruit::Quartz,
        "聖晶石",
    ),
];
const FRUIT_DIALOG: Anchor = anchor("preview-fruit-dialog", 233, 15, 212, 40);
const REFILL_TOP: Anchor = anchor("preview-refill-top", 525, 53, 30, 177);
const REFILL_LIST: Anchor = anchor("preview-refill-list", 140, 222, 202, 72);
const REFILL_BOTTOM: Anchor = anchor("preview-refill-bottom", 525, 143, 30, 174);
const REFILL_CLOSE: Anchor = anchor("preview-refill-close", 267, 314, 138, 45);
const SILVER: Anchor = anchor("item-silver", 148, 76, 184, 69);
const BRONZE: Anchor = anchor("item-bronze", 148, 237, 184, 69);
const BLUE: Anchor = anchor("item-blue", 148, BLUE_Y - 34, 184, 69);
const QUARTZ: Anchor = anchor("item-quartz", 148, QUARTZ_Y - 34, 184, 69);
const GOLD: Anchor = anchor("item-gold", 148, GOLD_Y - 34, 184, 69);

pub(crate) fn validate_mirrored_template(path: &Path) -> Result<()> {
    let ap_anchors = [
        CONFIRM_BUTTON,
        COMPACT_GOLD_TITLE,
        COMPACT_GOLD_DECIDE,
        FRUIT_DIALOG,
        REFILL_TOP,
        REFILL_LIST,
        REFILL_BOTTOM,
        REFILL_CLOSE,
        SILVER,
        BRONZE,
        BLUE,
        GOLD,
        QUARTZ,
        REPEAT,
        REPEAT_BUTTON,
    ];
    let Some(anchor) = ap_anchors
        .iter()
        .chain(CONFIRM_KINDS.iter().map(|(anchor, _, _)| anchor))
        .find(|anchor| path.file_stem().is_some_and(|stem| stem == anchor.label))
    else {
        return validate_template(path);
    };

    let mut usable = false;
    let mut impossible = Vec::new();
    let alternate = path.with_file_name(format!("{}-2x.png", anchor.label));
    for candidate in [path, alternate.as_path()] {
        let image = match File::open(candidate) {
            Ok(image) => image,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| candidate.display().to_string()),
        };
        if Template::read(image)
            .with_context(|| candidate.display().to_string())?
            .is_some_and(|template| template.fits(anchor.area))
        {
            usable = true;
        } else {
            impossible.push(candidate.display().to_string());
        }
    }
    let Rect(_, _, width, height) = anchor.area;
    ensure!(
        usable,
        "AP手本はゲーム画面の探索枠 {width}×{height} px に収まる鮮明な画像が必要です（通常版または -2x 版）{}",
        if impossible.is_empty() {
            String::new()
        } else {
            format!(" {}", impossible.join(", "))
        }
    );
    Ok(())
}

#[derive(Deserialize)]
struct CountRegions {
    ap: Option<[f64; 4]>,
    silver: [f64; 4],
    bronze: [f64; 4],
    blue: Option<[f64; 4]>,
    gold: Option<[f64; 4]>,
    quartz: Option<[f64; 4]>,
}

const QUARTZ_Y: usize = 97;
const GOLD_Y: usize = 178;
const BLUE_Y: usize = 191;

pub(crate) fn valid_refill_region(key: &str, region: [f64; 4]) -> bool {
    let y = match key {
        "gold" => GOLD_Y,
        "quartz" => QUARTZ_Y,
        "blue" => BLUE_Y,
        _ => return true,
    };
    count_rect(region)
        .is_some_and(|Rect(x, t, w, h)| x >= 408 && x + w <= 518 && t >= y - 36 && t + h <= y - 5)
}

pub struct Recognizer {
    server: crate::config::GameServer,
    root: std::path::PathBuf,
    origins: Option<CaptureOrigins>,
    templates: BTreeMap<String, Template>,
    hud_digit_templates: BTreeMap<String, Template>,
    count_regions: Option<CountRegions>,
}

impl Recognizer {
    pub fn open(root: &Path) -> Result<Self> {
        Self::for_server(root, Default::default())
    }
    pub fn for_server(root: &Path, server: crate::config::GameServer) -> Result<Self> {
        let calibration: Calibration =
            serde_json::from_slice(&fs::read(root.join("preview.json"))?)?;
        ensure!(
            calibration.size == [868, 440] && calibration.viewport == [98, 39, 697, 392],
            "unsupported preview calibration"
        );
        if let Some(origins) = &calibration.battle {
            ensure!(
                [origins.skills, origins.master, origins.cards]
                    .into_iter()
                    .all(|v| v <= 171),
                "invalid battle origin"
            );
        }
        let mut templates = BTreeMap::new();
        let mut hud_digit_templates = BTreeMap::new();
        for entry in fs::read_dir(root)? {
            let path = entry?.path();
            let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if path.extension().and_then(|extension| extension.to_str()) != Some("png")
                || name.starts_with("preview-party-") && name != "preview-party-2x"
                || !(name.starts_with("preview-")
                    || name.starts_with("item-")
                    || name == "confirm-ok")
            {
                continue;
            }
            let image = Pixels::read(File::open(&path)?)?;
            if let Some(template) = Template::new(&image) {
                templates.insert(name.to_owned(), template);
                if (name.starts_with(WAVE.label) || name.starts_with(TURN.label))
                    && let Some(template) = Template::new(&image.hud_digit_contrast())
                {
                    hud_digit_templates.insert(name.to_owned(), template);
                }
            }
        }
        let path = server.localized(root, "battle-result/text_battle_result_bond.png");
        if path.is_file() {
            let bond = Pixels::read(File::open(path)?)?;
            let bond = bond.resize_area(
                (bond.width * 697 + 1280) / 2560,
                (bond.height * 697 + 1280) / 2560,
            );
            if let Some(template) = Template::new(&bond) {
                templates.insert(WIN.label.to_owned(), template);
            }
        }
        let count_regions = match fs::read(root.join("counts.json")) {
            Ok(bytes) => Some(serde_json::from_slice(&bytes)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        Ok(Self {
            root: root.to_owned(),
            server,
            origins: calibration.battle,
            templates,
            hud_digit_templates,
            count_regions,
        })
    }

    fn locate(&self, frame: &Pixels, anchor: &Anchor) -> Option<Match> {
        let locate = |label: &str| {
            self.templates
                .get(label)
                .and_then(|t| t.locate(frame, anchor.area, anchor.threshold))
        };
        locate(anchor.label).or_else(|| locate(format!("{}-2x", anchor.label).as_str()))
    }

    fn number(
        &self,
        frame: &Pixels,
        anchor: &Anchor,
        similarity: crate::config::Similarity,
    ) -> Result<Option<u8>> {
        let mut found = None;
        let mut strongest = 0.0f64;
        for (name, template) in &self.templates {
            let Some(key) = name.strip_prefix(anchor.label) else {
                continue;
            };
            let digits = key.strip_suffix("-2x").unwrap_or(key);
            let Ok(value) = digits.parse::<u8>() else {
                continue;
            };
            if value == 0 || value.to_string() != digits {
                continue;
            }
            let Some(hit) = template.locate(frame, anchor.area, anchor.threshold) else {
                continue;
            };
            ensure!(
                found.is_none_or(|previous| previous == value),
                "conflicting HUD digits"
            );
            found = Some(value);
            strongest = strongest.max(hit.score);
        }
        ensure!(
            found.is_none() || strongest >= similarity.stage_counter(anchor.threshold),
            "HUD digits below the configured similarity"
        );
        Ok(found)
    }

    // A secondary reading from the calibrated HUD, not an inference from the
    // script's expected wave or turn. Both renderings must agree on the same
    // glyph location; plausible competing digits veto.
    fn verified_hud_digit(
        &self,
        frame: &Pixels,
        anchor: &Anchor,
        expected: u8,
        thresholds: [f64; 2],
        similarity: crate::config::Similarity,
    ) -> bool {
        let Some(crop) = frame.patch(anchor.area) else {
            return false;
        };
        let area = Rect(0, 0, crop.width, crop.height);
        let Some(normalized) = frame.patch(anchor.area).map(Pixels::hud_digit_contrast) else {
            return false;
        };
        let [raw_required, required] = thresholds.map(|n| similarity.stage_counter(n));
        let mut accepted: Option<[usize; 2]> = None;
        for (name, raw) in &self.templates {
            let Some(suffix) = name.strip_prefix(anchor.label) else {
                continue;
            };
            let number = suffix.strip_suffix("-2x").unwrap_or(suffix);
            let Ok(value) = number.parse::<u8>() else {
                continue;
            };
            if value == 0 || value.to_string() != number {
                continue;
            }
            let normalized_template = self.hud_digit_templates.get(name);
            if value != expected {
                if raw.locate_best(&crop, area, 0.95).is_some()
                    || normalized_template
                        .is_some_and(|t| t.locate_best(&normalized, area, 0.95).is_some())
                {
                    return false;
                }
                continue;
            }
            let (Some(a), Some(b)) = (
                raw.locate(&crop, area, raw_required),
                normalized_template.and_then(|t| t.locate(&normalized, area, required)),
            ) else {
                continue;
            };
            let same =
                |p: [usize; 2], q: [usize; 2]| p[0].abs_diff(q[0]) <= 1 && p[1].abs_diff(q[1]) <= 1;
            if !same(a.point, b.point) || accepted.is_some_and(|p| !same(p, a.point)) {
                return false;
            }
            accepted = Some(a.point);
        }
        accepted.is_some()
    }

    pub fn recognize(&self, file: &Path) -> Result<Recognition> {
        let (info, bytes) = pixels::decode(File::open(file)?)?;
        let frame = Pixels::from_decoded(&info, &bytes)?;
        let unknown = || Recognition {
            screen: "unknown",
            ..Default::default()
        };
        let frame = match (frame.width, frame.height) {
            (868, 440) => frame,
            (1736, 880) => frame.half_size(),
            _ if (frame.width * 9).abs_diff(frame.height * 16) <= 16 => {
                return Ok(recognize_order_change(&frame).unwrap_or_else(unknown));
            }
            _ => return Ok(unknown()),
        };
        if let Some(left) = self.origins.as_ref().map(|b| b.cards as usize)
            && let Some(game) = frame.patch(Rect(left, 39, 697, 392))
            && let Some(result) = recognize_order_change(&game)
        {
            return Ok(result);
        }
        // The search areas of attack and cards extend into the right gutter.
        let viewport = frame.patch(Rect(98, 39, 770, 392)).unwrap();
        let mut result = self.classify(&viewport).unwrap_or_else(unknown);
        if result.screen == "cards"
            && let Some(left) = self.origins.as_ref().map(|b| b.cards as usize)
        {
            let Some(crop) = frame.patch(Rect(left, 39, 697, 392)) else {
                return Ok(unknown());
            };
            let selected = cards::selection(&crop, &self.root, Default::default())?;
            result.cards = Some(cards::suits(&info, &bytes, left)?);
            result.nps = Some(selected.nps);
            result.picks = Some(selected.count);
        }
        Ok(result)
    }

    fn classify(&self, frame: &Pixels) -> Option<Recognition> {
        let has = |rule| self.locate(frame, rule).is_some();
        let support = has(&SUPPORT);
        let party = has(&PARTY);
        let battle = has(&HUD) && has(&ATTACK);
        let cards = has(&CARDS);
        let refresh = has(&REFRESH);
        let repeat = has(&REPEAT);
        let loot = has(&LOOT);
        let win = has(&WIN);
        let result = has(&RESULT) || win;
        let compact_gold = has(&COMPACT_GOLD_TITLE);
        let fruit = has(&FRUIT_DIALOG) || compact_gold;
        let top = has(&REFILL_TOP) && has(&REFILL_LIST);
        let bottom = has(&REFILL_BOTTOM);
        let support_only = support && !refresh;
        if [
            support_only,
            party,
            battle,
            cards,
            refresh,
            repeat,
            loot,
            result,
            fruit,
            top,
            bottom,
        ]
        .into_iter()
        .filter(|found| *found)
        .count()
            != 1
        {
            return None;
        }
        let mut observation = Recognition::default();
        observation.screen = match () {
            _ if support_only => "support",
            _ if party => "party",
            _ if battle => {
                let wave = u32::from(self.number(frame, &WAVE, Default::default()).ok()??);
                let turn = u32::from(self.number(frame, &TURN, Default::default()).ok()??);
                if wave > turn {
                    return None;
                }
                observation.wave = Some(wave);
                observation.turn = Some(turn);
                "battle"
            }
            _ if cards => "cards",
            _ if refresh && has(&REFRESH_YES) => "refresh_confirm",
            _ if repeat && has(&REPEAT_BUTTON) => "repeat",
            _ if loot && has(&NEXT) => "loot",
            _ if result => match (has(&EXP), has(&BOND_UP), win) {
                (true, false, false) => "exp",
                (false, true, false) => "bond_up",
                (false, false, true) => "win",
                _ => return None,
            },
            _ if fruit => return self.read_refill_confirmation(frame, compact_gold),
            _ if top => return Some(self.read_refill_top(frame)),
            _ if bottom => return self.read_refill(frame),
            _ => return None,
        };
        Some(observation)
    }

    fn read_repeat_ap(frame: &Pixels) -> Option<crate::recovery::RepeatAp> {
        let (current, cap) = ocr::ap(&frame.patch(Rect(322, 178, 110, 21))?)?;
        let cost = ocr::number(&frame.patch(Rect(365, 156, 53, 22))?)?;
        let ap = crate::recovery::RepeatAp { current, cap, cost };
        ap.valid().then_some(ap)
    }

    fn read_refill_top(&self, frame: &Pixels) -> Recognition {
        let mut result = Recognition {
            screen: "refill_top",
            ..Default::default()
        };
        if let Some(region) = self.count_regions.as_ref().and_then(|r| r.quartz) {
            self.read_extra_row(frame, &mut result, Fruit::Quartz, region);
        }
        if let Some(region) = self.count_regions.as_ref().and_then(|r| r.gold) {
            self.read_extra_row(frame, &mut result, Fruit::Gold, region);
        }
        result
    }

    // Gold is on the second row below quartz. Only use an inventory box
    // aligned with that row and a local template inside the same band.
    fn read_extra_row(
        &self,
        frame: &Pixels,
        result: &mut Recognition,
        kind: Fruit,
        region: [f64; 4],
    ) {
        let (key, band, y) = match kind {
            Fruit::Gold => ("gold", GOLD, GOLD_Y),
            Fruit::Quartz => ("quartz", QUARTZ, QUARTZ_Y),
            Fruit::Blue => ("blue", BLUE, BLUE_Y),
            _ => return,
        };
        if !valid_refill_region(key, region) || self.locate(frame, &band).is_none() {
            return;
        }
        if let Some(stock) = count_patch(frame, region).and_then(|p| ocr::number(&p)) {
            result.stock.insert(kind, stock);
            if stock > 0 && refill_row::enabled(frame, 697, 392, y as f64 / 392.) {
                result.items.insert(kind, [191. / 697., y as f64 / 392.]);
            }
        }
    }

    fn read_refill(&self, frame: &Pixels) -> Option<Recognition> {
        let regions = self.count_regions.as_ref()?;
        let mut result = Recognition {
            screen: "refill",
            ..Default::default()
        };
        for (kind, anchor, region) in [
            (Fruit::Silver, SILVER, regions.silver),
            (Fruit::Bronze, BRONZE, regions.bronze),
        ] {
            self.locate(frame, &anchor)?;
            result
                .stock
                .insert(kind, ocr::number(&count_patch(frame, region)?)?);
            let y = if kind == Fruit::Silver { 110.0 } else { 271.0 };
            if result.stock[&kind] > 0 && refill_row::enabled(frame, 697, 392, y / 392.) {
                result.items.insert(kind, [191.0 / 697.0, y / 392.0]);
            }
        }
        if let Some(region) = regions.blue {
            self.read_extra_row(frame, &mut result, Fruit::Blue, region);
        }
        result.bronze_required = ocr::japanese(&frame.patch(Rect(235, 277, 34, 20))?, |text| {
            let first = text.strip_suffix("個消")?;
            ocr::count(first).filter(|value| (1..=100).contains(value))
        });
        result.bronze_required?;
        if let Some((ap, cap)) = self.read_current_ap(frame) {
            result.ap = Some(ap);
            result.ap_cap = Some(cap);
        }
        Some(result)
    }

    fn read_current_ap(&self, frame: &Pixels) -> Option<(u32, u32)> {
        let Rect(left, top, width, height) = count_rect(self.count_regions.as_ref()?.ap?)?;
        ocr::ap(&frame.patch(Rect(left.checked_sub(20)?, top, width + 35, height))?)
    }

    fn read_refill_confirmation(&self, frame: &Pixels, compact_gold: bool) -> Option<Recognition> {
        if !compact_gold {
            return self.read_confirmation(frame);
        }
        let decision = self.locate(frame, &COMPACT_GOLD_DECIDE)?;
        let [x, y] = confirmation_button_center(frame, decision.point, COMPACT_GOLD_DECIDE.area)?;
        let read_line = |region, label| {
            ocr::japanese_at_scales(&frame.patch(region)?, &[2, 3, 4, 5, 7], |text| {
                let normalized = text.replace(' ', "");
                let digits = normalized.strip_prefix(label)?;
                ocr::ap_ratio(digits)
            })
        };
        ocr::japanese_at_scales(&frame.patch(Rect(209, 105, 260, 24))?, &[2, 3, 4, 5, 7], |text| {
            (text.replace(' ', "") == "黄金の果実を1個消費して").then_some(())
        })?;
        let (ap, cap) = read_line(Rect(226, 186, 238, 23), "現在のAP:")?;
        let (after_ap, after_cap) = read_line(Rect(210, 208, 258, 23), "回復後のAP:")?;
        let gain = ocr::japanese_at_scales(
            &frame.patch(Rect(173, 128, 330, 22))?,
            &[2, 3, 4, 5, 7],
            |text| {
                let text = text.replace(' ', "").replace('（', "(").replace('）', ")")
                    .replace('＋', "+").replace('％', "%");
                ocr::count(text.strip_prefix("APを100%(+")?.strip_suffix(")回復します")?)
            },
        )?;
        if !(1..=999).contains(&cap) || ap >= cap || gain != cap || after_cap != cap || after_ap != ap + cap {
            return None;
        }
        Some(Recognition {
            screen: "confirm",
            ap: Some(ap),
            ap_cap: Some(cap),
            after_ap: Some(after_ap),
            quantity: Some(1),
            compact_gold: true,
            selected: Some(Fruit::Gold),
            confirm_at: Some([x as f64 / 697., y as f64 / 392.]),
            ..Default::default()
        })
    }

    fn read_confirmation(&self, frame: &Pixels) -> Option<Recognition> {
        let button = self.locate(frame, &CONFIRM_BUTTON)?;
        let [x, y] = confirm_button_center(frame, button.point)?;
        let mut kinds = CONFIRM_KINDS
            .into_iter()
            .filter(|(anchor, _, _)| self.locate(frame, anchor).is_some());
        let (_, kind, name) = kinds.next()?;
        if kinds.next().is_some() {
            return None;
        }
        let (ap, cap) = self.read_current_ap(frame)?;
        let (after_ap, after_cap) = ocr::ap(&frame.patch(Rect(330, 244, 107, 20))?)?;
        let prefix = if kind == Fruit::Quartz {
            "聖晶石の消費数:".to_owned()
        } else {
            format!("{name}の果実の消費数:")
        };
        let quantity = ocr::japanese_at_scales(
            &frame.patch(Rect(226, 191, 220, 19))?,
            &[2, 3, 4, 5, 7],
            |text| {
                ocr::count(text.strip_prefix(&prefix)?.strip_suffix('個')?)
                    .filter(|value| (1..=100).contains(value))
            },
        )?;
        let stock = ocr::number(&frame.patch(Rect(401, 60, 73, 24))?)?;
        let quantity_max = ocr::number(&frame.patch(Rect(518, 150, 32, 24))?)?;
        let recovered = crate::recovery::gain(kind, cap);
        if cap != after_cap
            || recovered == 0
            || ap >= cap
            || !(quantity..=(cap - ap).div_ceil(recovered)).contains(&quantity_max)
            || quantity_max > stock
            || after_ap != ap.checked_add(quantity.checked_mul(recovered)?)?
        {
            return None;
        }
        Some(Recognition {
            screen: "confirm",
            ap: Some(ap),
            ap_cap: Some(cap),
            after_ap: Some(after_ap),
            quantity: Some(quantity),
            quantity_max: Some(quantity_max),
            selected: Some(kind),
            confirm_at: Some([x as f64 / 697.0, y as f64 / 392.0]),
            stock: [(kind, stock)].into(),
            ..Default::default()
        })
    }
}

fn confirm_button_center(frame: &Pixels, [x, y]: [usize; 2]) -> Option<[usize; 2]> {
    confirmation_button_center(frame, [x, y], CONFIRM_BUTTON.area)
}

fn confirmation_button_center(frame: &Pixels, [x, y]: [usize; 2], area: Rect) -> Option<[usize; 2]> {
    let (right, _) = area.end();
    let light = |column| frame.pixel(column, y) >= 120;
    let (left_face, right_face) = (x - 32, x + 32);
    if !light(left_face) || !light(right_face) {
        return None;
    }
    let left_edge = (area.0..left_face).rev().find(|&column| !light(column))? + 1;
    let right_edge = (right_face + 1..right).find(|&column| !light(column))? - 1;
    Some([(left_edge + right_edge) / 2, y])
}

fn count_patch(frame: &Pixels, region: [f64; 4]) -> Option<Pixels> {
    frame.patch(count_rect(region)?)
}

fn count_rect([x, y, w, h]: [f64; 4]) -> Option<Rect> {
    let values = [x, y, x + w, y + h];
    if !values.iter().all(|v| (0.0..=1.0).contains(v)) || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let [left, top, right, bottom] = [
        (x * 697.0).round() as usize,
        (y * 392.0).round() as usize,
        ((x + w) * 697.0).round() as usize,
        ((y + h) * 392.0).round() as usize,
    ];
    (left < right && top < bottom).then(|| Rect(left, top, right - left, bottom - top))
}
