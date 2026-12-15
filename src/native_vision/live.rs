use super::*;
use crate::{
    catalog::Catalog,
    vision::{Frame, Observation},
};
use anyhow::Context;
use sha2::{Digest, Sha256};
use std::io::Cursor;

#[derive(Default)]
pub(crate) struct LiveReader {
    snapshot: bool,
    calibrated: Option<Recognizer>,
    variant: Option<Recognizer>,
    faces: Option<faces::Faces>,
    details: Option<details::Reader>,
}

impl LiveReader {
    pub(crate) fn for_snapshot() -> Self {
        Self {
            snapshot: true,
            ..Default::default()
        }
    }

    pub(crate) fn observe(&mut self, input: &Frame, catalog: &Catalog) -> Result<Observation> {
        let result = self.read(input, catalog);
        if result.is_err() {
            self.details = None;
            self.faces = None;
        }
        result
    }

    fn read(&mut self, input: &Frame, catalog: &Catalog) -> Result<Observation> {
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
                mirrored_dimensions(w, h),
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
            let rgb = Pixels::rgb(&info, &bytes, area, [868, 440])?;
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
            reader.mirrored(&frame, &rgb, catalog, battle, &mut out)?;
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

            if out.screen == "battle"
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
                loot::observe(
                    &frame
                        .patch(Rect(x, 39, 697, 392))
                        .context("loot viewport")?,
                    catalog,
                    &mut out,
                )?;
            }
            let sx = |x: u32| (x as f64 * w as f64 / 868.).round_ties_even() as u32;
            let sy = |y: u32| (y as f64 * h as f64 / 440.).round_ties_even() as u32;
            out.geometry.rect = [left as u32 + sx(98), top as u32 + sy(39), sx(697), sy(392)];
            if let Some(ref mut origins) = out.capture_origins {
                origins.skills = left as u32 + sx(origins.skills);
                origins.master = left as u32 + sx(origins.master);
                origins.cards = left as u32 + sx(origins.cards);
            }
        } else {
            self.faces = None;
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
        Ok(out)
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
        rgb: &[u8],
        catalog: &Catalog,
        battle: &Recognizer,
        out: &mut Observation,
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
        let has = |rule| self.locate(&viewport, rule).is_some();
        let fruit = has(&FRUIT_DIALOG);
        let bottom = has(&REFILL_BOTTOM);
        let top = has(&REFILL_TOP) && has(&REFILL_LIST);
        let support = has(&SUPPORT);
        let party = has(&PARTY);
        let refresh = has(&REFRESH);
        let repeat = has(&REPEAT);
        let loot = has(&LOOT);
        let defeat = has(&DEFEAT);
        let win = has(&WIN);
        let result = has(&RESULT) || win;
        let hits = [
            fruit, bottom, top, support, party, refresh, repeat, loot, defeat, result,
        ]
        .into_iter()
        .filter(|v| *v)
        .count();
        if hits > 1 {
            out.screen_overlap = true;
            catalog.flow.observe(&centered, out, true);
            return Ok(());
        }
        if fruit || bottom || top {
            if has(&HUD) || has(&CARDS) {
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
                self.read_confirmation(&viewport)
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
        if support {
            rows::observe(frame, rgb, catalog, out)?;
            if out.support_empty && (has(&HUD) || has(&CARDS) || has(&ATTACK)) {
                out.screen = "unknown".into();
                out.screen_overlap = true;
                out.support_empty = false;
                out.refresh_ready = false;
            }
        } else if party {
            out.screen = "party".into();
            let primary = catalog.battle_party.as_ref().unwrap_or(&catalog.party);
            if has(&START) {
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
            combat::observe(frame, rgb, battle, &viewport, catalog, out)?;
            if out.screen == "unknown" {
                ordinary_mark =
                    has(&HUD) || has(&CARDS) || classic::classify(&centered, catalog, out, true);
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
        if out.screen == "win" {
            out.bond_prompt = has(&PROMPT);
        }
        catalog.flow.observe(&centered, out, ordinary_mark);
        Ok(())
    }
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
    (330..=1320).contains(&height) && (width * 440).abs_diff(height * 868) <= 868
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
