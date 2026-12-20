use super::*;
use crate::{
    catalog::Catalog,
    config::LootPngFormat,
    vision::{Frame, Observation},
};
use anyhow::Context;
use sha2::{Digest, Sha256};
use std::io::Cursor;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    FruitDialog,
    RefillBottom,
    RefillTop,
    RefillList,
    Support,
    Party,
    Refresh,
    Repeat,
    Loot,
    Defeat,
    Win,
    Result,
    Hud,
    Cards,
    Attack,
    Start,
    Prompt,
}

#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AnchorCheck {
    role: Role,
    pub(crate) rect: [u32; 4],
    matched: bool,
}

impl AnchorCheck {
    pub(crate) fn unique(&self, earlier: &[Self]) -> bool {
        !earlier.iter().any(|other| other.role == self.role)
    }
}

pub(crate) type Analysis = (Observation, Option<CalibratedLoot>, Vec<AnchorCheck>);

pub(crate) struct CalibratedLoot(Pixels);

impl CalibratedLoot {
    pub(crate) fn png(&self) -> Result<Vec<u8>> {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, self.0.width as u32, self.0.height as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.write_header()?.write_image_data(self.0.bytes())?;
        Ok(png)
    }
}

#[derive(Default)]
pub(crate) struct LiveReader {
    snapshot: bool,
    readings: ocr::Readings,
    calibrated: Option<Recognizer>,
    variant: Option<Recognizer>,
    faces: Option<faces::Faces>,
    details: Option<details::Reader>,
}

impl LiveReader {
    pub(crate) fn reset_observation_history(&mut self) {
        self.details = None;
        self.faces = None;
        self.readings = ocr::Readings::default();
    }

    pub(crate) fn for_snapshot() -> Self {
        Self {
            snapshot: true,
            ..Default::default()
        }
    }

    #[cfg(test)]
    pub(super) fn observe(&mut self, input: &Frame, catalog: &Catalog) -> Result<Observation> {
        self.observe_with_loot(input, catalog)
            .map(|(obs, _, _)| obs)
    }

    pub(crate) fn observe_with_loot(
        &mut self,
        input: &Frame,
        catalog: &Catalog,
    ) -> Result<Analysis> {
        let result = self.read(input, catalog);
        if result.is_err() {
            self.reset_observation_history();
        }
        result
    }

    fn read(&mut self, input: &Frame, catalog: &Catalog) -> Result<Analysis> {
        let (info, bytes) = pixels::decode(Cursor::new(&input.png))?;
        let size = [info.width, info.height];
        ensure!(
            input.geometry.pixels == [0, 0] || input.geometry.pixels == size,
            "mismatched window"
        );
        ensure!(info.width > info.height, "inactive or mismatched window");
        let mut out = Observation {
            id: input.id,
            geometry: input.geometry.clone(),
            screen: "unknown".into(),
            ..Default::default()
        };
        let raw = Pixels::from_decoded(&info, &bytes)?;
        let (w, h) = (raw.width, raw.height);
        let mut calibrated_loot = None;
        let mut checks = Vec::new();
        if catalog.mirrored {
            let (area, raw) = if let Some(canvas) = catalog.mirror_canvas {
                let rect = canvas.resolve(size)?;
                let [x, y, width, height] = rect.map(|v| v as usize);
                let area = Rect(x, y, width, height);
                out.mirror_canvas = Some(rect);
                (area, raw.patch(area).context("invalid mirroring canvas")?)
            } else {
                (Rect(0, 0, w, h), raw)
            };
            let Rect(left, top, w, h) = area;
            ensure!(
                mirrored_dimensions(w, h)
                    && (input.geometry.window == 0
                        || input.geometry.mirror_scale_matches(w as u64, h as u64)),
                "missing or mismatched mirroring calibration ({w}x{h}px)"
            );
            if self.calibrated.as_ref().is_none_or(|reader| {
                reader.root != catalog.templates || reader.server != catalog.server
            }) {
                self.calibrated = Some(Recognizer::for_server(&catalog.templates, catalog.server)?);
            }
            let reader = self.calibrated.as_ref().context("missing calibration")?;
            out.capture_origins = Some(
                reader
                    .origins
                    .clone()
                    .context("missing battle calibration")?,
            );
            let Rect(x, y, width, height) = SUPPORT_VIEW;
            out.geometry.rect = [x, y, width, height].map(|v| v as u32);
            let frame = mirror_size(raw);
            let rgb = || Pixels::rgb(&info, &bytes, area, [868, 440]);
            let battle = if let Some(path) = catalog
                .battle_templates
                .as_ref()
                .filter(|p| **p != reader.root)
            {
                if self
                    .variant
                    .as_ref()
                    .is_none_or(|v| v.root != *path || v.server != catalog.server)
                {
                    self.variant = Some(Recognizer::for_server(path, catalog.server)?);
                }
                self.variant.as_ref().context("missing battle variant")?
            } else {
                reader
            };
            self.readings
                .observe(|| reader.mirrored(&frame, rgb, catalog, battle, &mut out, &mut checks))?;
            let choices = catalog
                .battle_choice_dialogs
                .as_deref()
                .unwrap_or(&catalog.skill_choice_dialogs);
            if !choices.is_empty() {
                let area = Rect(
                    out.capture_origins.as_ref().unwrap().cards as usize,
                    39,
                    697,
                    392,
                );
                let dialog = frame
                    .patch(area)
                    .context("選択式スキルの画面範囲が不明です")?;
                choices.observe(&dialog, &mut out);
            }

            if matches!(out.screen.as_str(), "battle" | "battle_unread")
                && out.master_open == Some(false)
                && !catalog.transformation_forms.is_empty()
            {
                let left = out
                    .capture_origins
                    .as_ref()
                    .context("変身の基準位置なし")?
                    .cards as usize;
                let game = frame
                    .patch(Rect(left, 39, 697, 392))
                    .context("変身の画像範囲が不正です")?;
                for (&slot, forms) in &catalog.transformation_forms {
                    out.forms[usize::from(slot - 1)] = forms.read(&game);
                }
            }
            if let Some(reader) = &catalog.spell {
                let left = out
                    .capture_origins
                    .as_ref()
                    .context("令呪の基準位置なし")?
                    .cards as usize;
                let game = frame
                    .patch(Rect(left, 39, 697, 392))
                    .context("令呪の画像範囲が不正です")?;
                reader.observe(&game, &mut out);
            }
            let portraits = if let Some(spec) = &catalog.servant_details {
                details::Reader::read(
                    &mut self.details,
                    spec,
                    catalog.similarity,
                    &battle.root,
                    &frame,
                    self.snapshot,
                    &mut out,
                )?
            } else {
                None
            };
            if catalog.spam.is_empty() {
                faces::observe_cast_actors(&frame, &battle.root, &catalog.cast_actors, &mut out)?;
            }
            if catalog.track_card_owners {
                let root = catalog
                    .battle_templates
                    .as_ref()
                    .unwrap_or(&catalog.templates);
                self.faces = faces::Faces::observe(
                    self.faces.take(),
                    &frame,
                    root,
                    catalog.use_card_owner_templates,
                    catalog.servant_details.is_none() && catalog.track_servant_priority,
                    catalog.support_card_badges.as_deref(),
                    &mut out,
                );
                if !catalog.track_servant_priority {
                    out.card_owner_roster_verified = false;
                }
                if let (Some(faces), Some(portraits)) = (&mut self.faces, portraits) {
                    faces.set_details(portraits);
                }
            } else {
                self.faces = None;
            }
            if out.screen == "loot" {
                let x = out.capture_origins.as_ref().unwrap().cards as usize;
                let game = frame
                    .patch(Rect(x, 39, 697, 392))
                    .context("loot viewport")?;
                loot::observe(&game, catalog, &mut out)?;
                if out.loot_capture_eligible()
                    && catalog.loot.as_ref().is_some_and(|loot| {
                        loot.save_png && loot.png_format == LootPngFormat::Calibrated
                    })
                {
                    calibrated_loot = Some(CalibratedLoot(game));
                }
            }
            let sx = |x: u32| (x as f64 * w as f64 / 868.).round_ties_even() as u32;
            let sy = |y: u32| (y as f64 * h as f64 / 440.).round_ties_even() as u32;
            for check in &mut checks {
                let [x, y, w, h] = check.rect;
                check.rect = [
                    left as u32 + sx(x),
                    top as u32 + sy(y),
                    sx(x + w) - sx(x),
                    sy(y + h) - sy(y),
                ];
            }
            out.geometry.rect = [left as u32 + sx(98), top as u32 + sy(39), sx(697), sy(392)];
            if let Some(ref mut origins) = out.capture_origins {
                origins.skills = left as u32 + sx(origins.skills);
                origins.master = left as u32 + sx(origins.master);
                origins.cards = left as u32 + sx(origins.cards);
            }
        } else {
            self.faces = None;
            self.readings = ocr::Readings::default();
            let area = normal_view(&raw)?;
            let x = area.0;
            let game = if x == 0 {
                raw
            } else {
                raw.patch(area).context("invalid viewport")?
            };
            let rgb = Pixels::rgb(&info, &bytes, area, [game.width, h])?;
            out.geometry.rect = [0, 0, game.width as u32, h as u32];
            layout::observe(&game, &rgb, catalog, &mut out)?;
            if out.screen == "loot" {
                loot::observe(&game, catalog, &mut out)?;
            }
            out.geometry.rect[0] = x as u32;
        }
        Ok((out, calibrated_loot, checks))
    }
}

const START: Anchor = anchor("preview-start", 585, 321, 147, 71);
const DEFEAT: Anchor = anchor("preview-defeat", 216, 78, 265, 158);
const PROMPT: Anchor = Anchor {
    threshold: 0.9,
    ..anchor("preview-bond-prompt", 174, 329, 314, 47)
};

impl Recognizer {
    fn mirrored(
        &self,
        frame: &Pixels,
        rgb: impl FnOnce() -> Result<Vec<u8>>,
        catalog: &Catalog,
        battle: &Recognizer,
        out: &mut Observation,
        checks: &mut Vec<AnchorCheck>,
    ) -> Result<()> {
        let viewport = frame
            .patch(Rect(98, 39, 770, 392))
            .context("invalid viewport")?;
        let left = out
            .capture_origins
            .as_ref()
            .context("centered origin")?
            .cards as usize;
        let centered = frame
            .patch(Rect(left, 39, 697, 392))
            .context("invalid centered viewport")?;
        if order_change::observe(&centered, out) {
            catalog.flow.observe(&centered, out, true);
            return Ok(());
        }
        let has = |rule: &Anchor| self.locate(&viewport, rule).is_some();
        // Reuse the actual search, including its short circuits. Keep this
        // metadata separate from Observation so it cannot affect decisions.
        let mut probe = |role, rule: &Anchor| {
            let matched = has(rule);
            let Rect(x, y, w, h) = rule.area;
            if !checks.iter().any(|check| check.role == role) {
                checks.push(AnchorCheck {
                    role,
                    rect: [98 + x, 39 + y, w, h].map(|v| v as u32),
                    matched,
                });
            }
            matched
        };
        let compact_gold = has(&COMPACT_GOLD_TITLE);
        let fruit = probe(
            Role::FruitDialog,
            if compact_gold { &COMPACT_GOLD_TITLE } else { &FRUIT_DIALOG },
        );
        let bottom = probe(Role::RefillBottom, &REFILL_BOTTOM);
        let top = probe(Role::RefillTop, &REFILL_TOP) && probe(Role::RefillList, &REFILL_LIST);
        let support = probe(Role::Support, &SUPPORT);
        let party = probe(Role::Party, &PARTY);
        let refresh = probe(Role::Refresh, &REFRESH);
        let repeat = probe(Role::Repeat, &REPEAT);
        let loot = probe(Role::Loot, &LOOT);
        let defeat = probe(Role::Defeat, &DEFEAT);
        let win = probe(Role::Win, &WIN);
        let result = probe(Role::Result, &RESULT) || win;
        let support_only = support && !refresh;
        let hits = [
            fruit,
            bottom,
            top,
            support_only,
            party,
            refresh,
            repeat,
            loot,
            defeat,
            result,
        ]
        .into_iter()
        .filter(|v| *v)
        .count();
        // A row or a start button can survive a partial redraw. Do not treat a
        // mixed support/battle capture as a selectable list or a debit receipt.
        if hits > 1
            || ((support || party || refresh)
                && (probe(Role::Hud, &HUD)
                    || probe(Role::Cards, &CARDS)
                    || probe(Role::Attack, &ATTACK)))
        {
            out.screen_overlap = true;
            catalog.flow.observe(&centered, out, true);
            return Ok(());
        }
        if fruit || bottom || top {
            if probe(Role::Hud, &HUD) || probe(Role::Cards, &CARDS) {
                out.screen_overlap = true;
                catalog.flow.observe(&centered, out, true);
                return Ok(());
            }
            if !fruit
                && catalog.natural_ap_wait
                && let Some(close) = self.locate(&viewport, &REFILL_CLOSE)
            {
                let [x, y] = close.point;
                out.refill_close_at = Some([x as f64 / 697.0, y as f64 / 392.0]);
            }
            let recovery = if fruit {
                self.read_refill_confirmation(&viewport, compact_gold)
            } else if bottom {
                self.read_refill(&viewport)
            } else {
                Some(self.read_refill_top(&viewport))
            };
            if let Some(r) = recovery {
                out.screen = r.screen.into();
                out.stock = r.stock;
                out.items = r.items;
                out.selected = r.selected;
                out.ap = r.ap;
                out.ap_cap = r.ap_cap;
                out.after_ap = r.after_ap;
                out.quantity = r.quantity;
                out.quantity_max = r.quantity_max;
                out.compact_gold = r.compact_gold;
                out.bronze_required = r.bronze_required;
                out.confirm_at = r.confirm_at;
            } else if bottom && out.refill_close_at.is_some() {
                out.screen = "refill".into();
            }
            catalog.flow.observe(&centered, out, true);
            return Ok(());
        }
        let root = catalog
            .battle_templates
            .as_ref()
            .unwrap_or(&catalog.templates);
        let mut ordinary_mark = hits > 0 && !defeat;
        if support_only {
            rows::observe(frame, &rgb()?, catalog, out)?;
        } else if party {
            out.screen = "party".into();
            let primary = catalog.battle_party.as_ref().unwrap_or(&catalog.party);
            if probe(Role::Start, &START) {
                out.party_ok = party_matches(&viewport, primary, root)?;
                if let Some(reader) = &catalog.party_selection {
                    out.party_selection = reader.observe(&viewport);
                }
            }
        } else if hits == 1 {
            out.screen = match () {
                _ if defeat => "defeat",
                _ if refresh && has(&REFRESH_YES) => "refresh_confirm",
                _ if repeat && has(&REPEAT_BUTTON) => "repeat",
                _ if loot && has(&NEXT) => "loot",
                _ if result => match (has(&EXP), has(&BOND_UP), win) {
                    (true, false, false) => "exp",
                    (false, true, false) => "bond_up",
                    (false, false, true) => "win",
                    _ => "unknown",
                },
                _ => "unknown",
            }
            .into();
            if catalog.natural_ap_wait && out.screen == "repeat" {
                out.repeat_ap = Self::read_repeat_ap(&viewport);
            }
        } else {
            let rgb = rgb()?;
            let rgb = rgb.as_slice();
            combat::observe(frame, rgb, battle, &viewport, catalog, out)?;
            if out.screen == "unknown" {
                ordinary_mark = probe(Role::Hud, &HUD)
                    || probe(Role::Cards, &CARDS)
                    || classic::classify(&centered, catalog, out, true);
            }
            if out.screen == "cards" {
                let selected = cards::selection(&centered, root, catalog.similarity)?;
                out.nps = selected.nps;
                out.picks = selected.count;
                out.selected_widgets = Some(selected.widgets);
                if !catalog.spam.is_empty() {
                    faces::observe_cast_actors(frame, root, &catalog.cast_actors, out)?;
                    out.spam_nps = cards::named_nps(&centered, root, catalog, &out.front_actors)?;
                }
                if catalog.track_np_colors {
                    let ready = out
                        .nps
                        .iter()
                        .chain(&out.spam_nps)
                        .copied()
                        .collect::<Vec<_>>();
                    out.np_colors =
                        cards::np_colors(&centered, rgb, left, root, &ready, catalog.similarity);
                }
                out.cards = cards::read_suits(868, 440, 3, rgb, left)?;
                let disabled = cards::exclude_disabled(&centered, &mut out.cards)?;
                if catalog.track_servant_priority {
                    out.disabled_cards = disabled;
                }
                if catalog.track_card_affinities {
                    let reduced =
                        Pixels::resize_rgb(rgb, 868, Rect(left, 39, 697, 392), [697, 392]);
                    out.card_affinities = AffinityMarkers::open(root)?.read(&reduced, &out.cards);
                }
            }
        }
        if out.screen == "unknown"
            && !ordinary_mark
            && jp_friend_request(&viewport)
        {
            out.screen = "friend_request".into();
            ordinary_mark = true;
        }
        if out.screen == "win" {
            out.bond_prompt = probe(Role::Prompt, &PROMPT)
                || (!self.templates.contains_key(PROMPT.label)
                    && !self.templates.contains_key(&format!("{}-2x", PROMPT.label))
                    && read_touch_prompt(&viewport));
        } else if out.screen == "exp" {
            // The EXP prompt can appear after the results overlay animates.
            out.exp_prompt = probe(Role::Prompt, &PROMPT) || read_touch_prompt(&viewport);
        }
        catalog.flow.observe(&centered, out, ordinary_mark);
        Ok(())
    }
}

// The Japanese friend dialog can disable the right-hand button when
// the other player is at capacity. Identify the question and safe left exit
// instead of matching the appearance of the right-hand button.
fn jp_friend_request(viewport: &Pixels) -> bool {
    let check = |rect, terms: &[&str]| {
        viewport.patch(rect).is_some_and(|strip| {
            ocr::japanese_at_scales(&strip, &[2, 3, 4], |text| {
                terms.iter().all(|term| text.contains(term)).then_some(true)
            }) == Some(true)
        })
    };
    check(Rect(196, 110, 285, 25), &["フレンド申請", "送りますか"])
        && check(Rect(124, 323, 96, 24), &["終了する"])
}

fn read_touch_prompt(viewport: &Pixels) -> bool {
    let Some(strip) = viewport.patch(Rect(210, 338, 250, 29)) else {
        return false;
    };
    ocr::japanese_at_scales(&strip, &[2, 3, 4], |text| {
        (text.contains("画面をタッチ") || text.contains("タッチしてください")).then_some(true)
    }) == Some(true)
}

fn party_matches(viewport: &Pixels, primary: &Path, root: &Path) -> Result<bool> {
    if !primary.is_file() {
        return Ok(false);
    }
    let bytes = fs::read(primary)?;
    let reference = Pixels::read(Cursor::new(&bytes))?;
    let game = viewport
        .patch(Rect(0, 0, 697, 392))
        .context("party viewport")?
        .resize_cubic(1920, 1080);
    let matches = |image: &Pixels| {
        image.width == reference.width
            && image.height == reference.height
            && Template::new(image)
                .is_some_and(|t| t.locate(&game, Rect(0, 0, 1920, 1080), 0.94).is_some())
    };
    if matches(&reference) {
        return Ok(true);
    }
    let prefix = format!("preview-party-{:x}-", Sha256::digest(bytes));
    for entry in fs::read_dir(root)? {
        let path = entry?.path();
        if path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with(&prefix) && s.ends_with(".png"))
            && matches(&Pixels::read(File::open(path)?)?)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) const SUPPORT_VIEW: Rect = Rect(98, 39, 697, 392);
pub(super) fn mirrored_dimensions(width: usize, height: usize) -> bool {
    (330..=1320).contains(&height) && crate::config::mirror_aspect(width as u64, height as u64)
}

pub(super) fn normal_view(raw: &Pixels) -> Result<Rect> {
    let (w, h) = (raw.width, raw.height);
    let x = if w as f64 / h as f64 > 1.81 {
        ((w as f64 - h as f64 * 16. / 9.) / 2.).round_ties_even() as usize
    } else {
        0
    };
    ensure!(
        ((w - 2 * x) as f64 / h as f64 - 16. / 9.).abs() <= 0.04,
        "unknown viewport"
    );
    if x > 0 {
        for edge in [0, w - x] {
            let sum: u64 = (0..h)
                .map(|y| {
                    (edge..edge + x)
                        .map(|xx| u64::from(raw.pixel(xx, y)))
                        .sum::<u64>()
                })
                .sum();
            ensure!(sum <= 15 * (h * x) as u64, "unverified wide viewport");
        }
    }
    Ok(Rect(x, 0, w - 2 * x, h))
}

pub(super) fn mirror_size(raw: Pixels) -> Pixels {
    match (raw.width, raw.height) {
        (868, 440) => raw,
        (1736, 880) => raw.half_size(),
        _ => raw.resize_area(868, 440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::MirrorCanvas, mirror::Geometry, vision::Vision};

    fn encode(width: usize, height: usize, color: png::ColorType, bytes: &[u8]) -> Vec<u8> {
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, width as u32, height as u32);
        encoder.set_color(color);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(bytes)
            .unwrap();
        png
    }

    fn quest(mirrored: bool, enabled: bool) -> Result<crate::config::Quest> {
        crate::config::parse(&format!(
            "version: 1\nquest: q\nparty: p\nruns: 2\nsupport: {{}}\n\
            turns: [{{wave: 1, actions: []}}]\nmirrored: {mirrored}\nloot:\n  \
            save_png: {enabled}\n  png_format: calibrated\n"
        ))
    }

    #[test]
    fn calibrated_loot_requires_mirrored_capture_and_save_png() {
        assert_eq!(
            quest(true, true).unwrap().loot.unwrap().png_format,
            LootPngFormat::Calibrated
        );
        for (mirrored, enabled) in [(false, true), (true, false)] {
            assert!(
                quest(mirrored, enabled)
                    .unwrap_err()
                    .to_string()
                    .contains("loot.png_format: calibrated")
            );
        }
    }

    #[test]
    fn calibrated_loot_saves_the_recognition_input_with_scaled_and_padded_capture() -> Result<()> {
        let mut seed = 28_u32;
        let mut reader = Vision::open()?;
        for (w, h, scale, left, top) in [
            (868, 440, 1, 0, 0),
            (650, 330, 1, 31, 18),
            (650, 330, 2, 31, 18),
            (868, 440, 2, 76, 32),
        ] {
            let tmp = tempfile::tempdir()?;
            let root = tmp.path();
            fs::write(
                root.join("preview.json"),
                r#"{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":98,"master":98,"cards":86}}"#,
            )?;
            let (cw, ch) = (w * scale, h * scale);
            let (ow, oh) = ((w + 2 * left) * scale, (h + 2 * top) * scale);
            let mut rgba = Vec::with_capacity(cw * ch * 4);
            let mut gray = Vec::with_capacity(cw * ch);
            for _ in 0..cw * ch {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let [r, g, b, _] = seed.to_be_bytes();
                rgba.extend_from_slice(&[r, g, b, 254]);
                gray.push(
                    ((77 * u32::from(r) + 150 * u32::from(g) + 29 * u32::from(b)) / 256) as u8,
                );
            }
            let gray = Pixels::read(Cursor::new(encode(
                cw,
                ch,
                png::ColorType::Grayscale,
                &gray,
            )))?;
            let normalized = match (cw, ch) {
                (868, 440) => gray,
                (1736, 880) => gray.half_size(),
                _ => gray.resize_area(868, 440),
            };
            for (label, area) in [
                (LOOT.label, Rect(130, 45, 24, 18)),
                (NEXT.label, Rect(666, 361, 24, 18)),
            ] {
                let patch = normalized.patch(area).unwrap();
                fs::write(
                    root.join(format!("{label}.png")),
                    CalibratedLoot(patch).png()?,
                )?;
            }
            let catalog = Catalog {
                mirrored: true,
                mirror_canvas: (left != 0).then_some(MirrorCanvas {
                    window: [(w + 2 * left) as u32, (h + 2 * top) as u32],
                    crop: [left as u32, top as u32, w as u32, h as u32],
                }),
                templates: root.into(),
                loot: quest(true, true)?.loot,
                ..Default::default()
            };
            let mut outer = [250, 1, 229, 255].repeat(ow * oh);
            for (y, row) in rgba.chunks_exact(cw * 4).enumerate() {
                let start = ((y + top * scale) * ow + left * scale) * 4;
                outer[start..start + row.len()].copy_from_slice(row);
            }
            let mut frame = Frame {
                id: 1,
                geometry: Geometry {
                    window: 7,
                    points_size: [(ow / scale) as u32, (oh / scale) as u32],
                    pixels: [ow as u32, oh as u32],
                    ..Default::default()
                },
                png: encode(ow, oh, png::ColorType::Rgba, &outer),
            };
            if (cw, ch) == (1300, 660) {
                let original = frame.geometry.points_size;
                frame.geometry.points_size = frame.geometry.pixels;
                assert!(reader.observe(&frame, &catalog).is_err());
                frame.geometry.points_size = original;
            }
            let (first, _, checks) =
                super::LiveReader::default().observe_with_loot(&frame, &catalog)?;
            let loot = checks.iter().find(|c| c.role == super::Role::Loot).unwrap();
            assert!(loot.matched);
            assert!(
                checks
                    .iter()
                    .any(|c| c.role == super::Role::Party && !c.matched)
            );
            assert!(!checks.iter().any(|c| c.role == super::Role::Start));
            if w == 868 {
                assert_eq!(
                    loot.rect,
                    [
                        (left + 125) * scale,
                        (top + 39) * scale,
                        183 * scale,
                        51 * scale
                    ]
                    .map(|x| x as u32)
                );
            }
            frame.id = 2;
            let checked = reader.observe(&frame, &catalog)?;
            crate::mirror::same_target(&first, &checked)?;
            assert_eq!(checked.screen, "loot", "{cw}x{ch} canvas");
            assert!(checked.loot.is_some());
            assert!(reader.loot_screenshot(first.id).is_err());
            let image = reader.loot_screenshot(checked.id)?;
            let (header, saved) = pixels::decode(Cursor::new(image.as_ref()))?;
            assert_eq!([header.width, header.height], [697, 392]);
            assert_eq!(header.color_type, png::ColorType::Grayscale);
            assert_eq!(
                saved,
                normalized.patch(Rect(86, 39, 697, 392)).unwrap().bytes()
            );

            frame.id = 3;
            frame.geometry.window = 0;
            assert_eq!(reader.observe(&frame, &catalog)?.screen, "loot");
            assert!(reader.loot_screenshot(frame.id).is_err());
            assert!(reader.loot_screenshot(checked.id).is_err());

            frame.id = 4;
            frame.geometry.window = 7;
            outer.fill(90);
            frame.png = encode(ow, oh, png::ColorType::Rgba, &outer);
            assert_eq!(reader.observe(&frame, &catalog)?.screen, "unknown");
            assert!(reader.loot_screenshot(frame.id).is_err());
            assert!(reader.loot_screenshot(checked.id).is_err());
        }
        let double_small = Catalog {
            mirrored: true,
            mirror_canvas: Some(MirrorCanvas {
                window: [712, 366],
                crop: [31, 18, 650, 330],
            }),
            loot: quest(true, true)?.loot,
            ..Default::default()
        };
        let size = [1424, 735];
        let frame = Frame {
            id: 5,
            geometry: Geometry {
                window: 7,
                points_size: [712, 366],
                pixels: size,
                ..Default::default()
            },
            png: encode(
                size[0] as usize,
                size[1] as usize,
                png::ColorType::Grayscale,
                &vec![90; (size[0] * size[1]) as usize],
            ),
        };
        let error = reader.observe(&frame, &double_small).unwrap_err();
        assert!(error.to_string().contains("mirror_canvas"));
        assert!(reader.loot_screenshot(frame.id).is_err());
        Ok(())
    }
}
