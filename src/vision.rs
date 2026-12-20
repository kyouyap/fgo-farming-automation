use crate::catalog::Catalog;
use crate::config::LootPngFormat;
use crate::native_vision::CalibratedLoot;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant, SystemTime};
pub(crate) const MAX_DIAGNOSTIC_FRAME_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Default)]
pub struct Frame {
    pub id: u64,
    pub geometry: crate::mirror::Geometry,
    pub png: Vec<u8>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Row {
    pub player_alias: Option<String>,
    pub y: f64,
    pub fingerprint: Option<String>,
    #[serde(skip)]
    pub header_pixels: Arc<[u8]>,
    pub images_match: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_servant_match: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_friend_match: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equipped_ce_match: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fga_friend: Option<bool>,
    pub name: Option<String>,
    pub np: Option<String>,
    pub np_level: Option<u32>,
    pub grand: Option<bool>,
    pub max_ascended: Option<bool>,
    pub class_score: Option<u32>,
    pub grand_score: Option<u32>,
    pub bond_np50: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bond_ce_effect: Option<crate::config::BondCeEffect>,
    pub reward_ce_matched: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_normal_ce: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preferred_reward_ce: Option<String>,
    pub reward_mlb: Option<bool>,
    pub level: Option<u32>,
    pub skills: [Option<u32>; 3],
    pub panel: Option<String>,
    pub ce: Option<u32>,
    pub route_ce: Option<String>,
    pub mlb: Option<bool>,
    pub friend: Option<bool>,
}
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct SkillChoiceObservation {
    pub dialog: String,
    pub options: Vec<[usize; 2]>,
}

impl SkillChoiceObservation {
    pub(crate) fn button(&self, id: &str, option: u8) -> Option<[usize; 2]> {
        if self.dialog != id || !matches!(self.options.len(), 2 | 3) {
            return None;
        }
        dialog_button(
            self.options.iter().copied(),
            self.options
                .get(usize::from(option.checked_sub(1)?))
                .copied()?,
        )
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct SkillTargetObservation {
    pub dialog: String,
    pub targets: std::collections::BTreeMap<u8, [usize; 2]>,
}

impl SkillTargetObservation {
    pub(crate) fn button(&self, id: &str, target: u8) -> Option<[usize; 2]> {
        if self.dialog != id || !self.targets.keys().all(|slot| (1..=3).contains(slot)) {
            return None;
        }
        dialog_button(self.targets.values().copied(), *self.targets.get(&target)?)
    }
}

fn dialog_button(
    buttons: impl Iterator<Item = [usize; 2]> + Clone,
    selected: [usize; 2],
) -> Option<[usize; 2]> {
    let [width, height] = crate::config::FLOW_SIZE;
    buttons
        .clone()
        .enumerate()
        .all(|(i, [x, y])| {
            x < width && y < height && !buttons.clone().take(i).any(|point| point == [x, y])
        })
        .then_some(selected)
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct CaptureOrigins {
    pub skills: u32,
    pub master: u32,
    pub cards: u32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct PartySelection {
    pub current: u8,
    pub target: u8,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct OrderChangeSelection {
    pub front: Option<u8>,
    pub back: Option<u8>,
}

impl OrderChangeSelection {
    pub(crate) fn before_select(
        self,
        change: crate::config::OrderChange,
        row: crate::config::OrderChangeRow,
    ) -> bool {
        use crate::config::OrderChangeRow::*;
        self.back.is_none()
            && self.front
                == match row {
                    Front => None,
                    Back => Some(change.front()),
                }
    }

    pub(crate) fn matches(self, change: crate::config::OrderChange) -> bool {
        self.front == Some(change.front()) && self.back == Some(change.back())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CardWidget {
    Face(u8),
    Np(u8),
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Observation {
    #[serde(skip)]
    pub pause_epoch: u64,
    /// How many times the mirroring window was acquired again (Mission
    /// Control, hidden or missing) before this frame. Like `pause_epoch`,
    /// it is not part of the pre-send comparison.
    #[serde(skip)]
    pub window_gap: u64,
    #[serde(skip)]
    pub detail_slot: Option<u8>,
    #[serde(skip)]
    pub detail_button: Option<[usize; 2]>,
    #[serde(skip)]
    pub detail_pixels: Vec<u8>,
    #[serde(skip)]
    pub detail_np_turns: Option<u8>,
    #[serde(skip)]
    pub details_ready: bool,
    #[serde(skip)]
    pub forms: [Option<u8>; 3],
    pub bond_prompt: bool,
    pub exp_prompt: bool,
    pub flow_button: Option<[f64; 2]>,
    pub spell: Option<crate::command_spell::Evidence>,
    #[serde(skip)]
    pub loot_page: Option<crate::loot_pages::Page>,
    pub loot: Option<std::collections::BTreeMap<String, u32>>,
    pub capture_origins: Option<CaptureOrigins>,
    #[serde(skip)]
    pub mirror_canvas: Option<[u32; 4]>,
    pub id: u64,
    pub geometry: crate::mirror::Geometry,
    pub screen: String,
    pub screen_overlap: bool,
    pub rows: Vec<Row>,
    pub wave: Option<u8>,
    pub turn: Option<u32>,
    /// The Wave counter of a battle screen, to track stages without digits.
    #[serde(skip)]
    pub stage: Option<crate::native_vision::StageCounter>,
    /// The digits of this battle came from a calibrated secondary reading
    /// (the Wave 1 opening, or Wave 2/3 with a read turn). Like
    /// `pause_epoch`, it is not part of the pre-send comparison.
    #[serde(skip)]
    pub stage_secondary: bool,
    pub ready: Vec<u8>,
    pub spent: Vec<u8>,
    pub spam_ready: Vec<u8>,
    pub spam_spent: Vec<u8>,
    pub master_open: Option<bool>,
    pub master_ready: Vec<u8>,
    pub master_spent: Vec<u8>,
    pub order_change: Option<OrderChangeSelection>,
    pub skill_choice: Option<SkillChoiceObservation>,
    pub skill_target: Option<SkillTargetObservation>,
    pub enemies: Vec<u8>,
    pub priority_enemies: Vec<u8>,
    pub enemy_target: Option<u8>,
    pub front_actors: [Option<String>; 3],
    pub nps: Vec<u8>,
    pub spam_nps: Vec<u8>,
    pub np_colors: [Option<crate::config::Color>; 3],
    pub picks: u8,
    pub selected_widgets: Option<[Option<CardWidget>; 2]>,
    pub card_back: Option<[usize; 2]>,
    pub cards: [Option<crate::config::Color>; 5],
    pub disabled_cards: [bool; 5],
    pub card_affinities: [Option<crate::config::Affinity>; 5],
    pub card_owners: [Option<u8>; 5],
    pub card_owner_roster_verified: bool,
    pub party_ok: bool,
    pub party_selection: Option<PartySelection>,
    pub caster_tab: Option<bool>,
    pub first_portrait: Vec<u8>,
    pub support_empty: bool,
    pub all_tab: Option<bool>,
    pub class_tab: Option<(crate::config::SupportClass, bool)>,
    pub end: bool,
    pub scroll_position: Option<u32>,
    pub last_level: Option<u32>,
    pub refresh_ready: bool,
    pub ap: Option<u32>,
    pub ap_cap: Option<u32>,
    pub repeat_ap: Option<crate::recovery::RepeatAp>,
    pub refill_close_at: Option<[f64; 2]>,
    pub stock: std::collections::HashMap<crate::config::Fruit, u32>,
    pub items: std::collections::HashMap<crate::config::Fruit, [f64; 2]>,
    pub selected: Option<crate::config::Fruit>,
    pub quantity: Option<u32>,
    pub after_ap: Option<u32>,
    pub quantity_max: Option<u32>,
    pub compact_gold: bool,
    pub bronze_required: Option<u32>,
    pub confirm_at: Option<[f64; 2]>,
}
#[derive(Clone)]
pub(crate) struct CaptureView {
    geometry: crate::mirror::Geometry,
    origins: Option<CaptureOrigins>,
    canvas: Option<[u32; 4]>,
    pause_epoch: u64,
}

impl CaptureView {
    pub(crate) fn capture(o: &Observation) -> Option<Self> {
        o.capture_origins.as_ref()?;
        Self::capture_window(o)
    }

    pub(crate) fn capture_window(o: &Observation) -> Option<Self> {
        if o.geometry.window == 0 || o.screen_overlap {
            return None;
        }
        Some(Self {
            geometry: o.geometry.clone(),
            origins: o.capture_origins.clone(),
            canvas: o.mirror_canvas,
            pause_epoch: o.pause_epoch,
        })
    }
    pub(crate) fn continues(&self, o: &Observation) -> bool {
        !o.screen_overlap
            && self.geometry == o.geometry
            && o.capture_origins == self.origins
            && o.mirror_canvas == self.canvas
            && o.pause_epoch == self.pause_epoch
    }
}

#[derive(Clone)]
pub(crate) struct TurnView {
    view: CaptureView,
    wave: u8,
    turn: u32,
}
impl TurnView {
    pub(crate) fn capture(o: &Observation) -> Option<Self> {
        Some(Self {
            view: CaptureView::capture(o)?,
            wave: o.wave?,
            turn: o.turn?,
        })
    }
    pub(crate) fn continues(&self, o: &Observation) -> bool {
        self.view.continues(o)
            && o.wave.is_none_or(|wave| wave == self.wave)
            && o.turn.is_none_or(|turn| turn == self.turn)
    }
}

impl Observation {
    pub(crate) fn verified_empty_support(&self) -> bool {
        self.support_empty
            && self.screen == "support"
            && !self.screen_overlap
            && self.geometry.window != 0
            && self.capture_origins.is_some()
            && self.scroll_position.is_none()
            && self.rows.is_empty()
            && self.first_portrait.is_empty()
    }

    pub fn card_selection_complete(&self) -> bool {
        self.selected_widgets
            .is_none_or(|selected| match (self.picks, selected) {
                (0, [None, None]) | (1, [Some(_), None]) => true,
                (2, [Some(first), Some(second)]) => first != second,
                _ => false,
            })
    }

    pub(crate) fn verified_party_selection(&self, target: u8) -> Option<PartySelection> {
        self.party_selection.filter(|selection| {
            self.screen == "party"
                && !self.screen_overlap
                && self.capture_origins.is_some()
                && self.geometry.window != 0
                && selection.target == target
                && (1..=crate::config::PARTY_SLOTS).contains(&selection.current)
        })
    }

    pub(crate) fn tab_selected(&self, tab: crate::config::SupportClass) -> Option<bool> {
        if tab == crate::config::SupportClass::All && self.all_tab.is_some() {
            self.all_tab
        } else {
            self.class_tab
                .filter(|(observed, _)| *observed == tab)
                .map(|(_, on)| on)
        }
    }
    pub(crate) fn bond_capture_label(&self) -> Option<&'static str> {
        if self.screen_overlap {
            return None;
        }
        match self.screen.as_str() {
            "win" => Some("bond"),
            "bond_up" => Some("bond-up"),
            "bond_reward" if self.flow_button.is_some() => Some("bond-reward"),
            _ => None,
        }
    }

    pub(crate) fn safe_capture_surface(&self) -> bool {
        let g = &self.geometry;
        let [w, h] = g.pixels.map(u64::from);
        let [pw, ph] = g.points_size.map(u64::from);
        g.window != 0
            && w > h
            && h > 0
            && pw > ph
            && ph > 0
            && (w * ph).abs_diff(h * pw) <= w
            && self.rows.is_empty()
            && self.first_portrait.is_empty()
            && !self.screen_overlap
            && !self.bond_prompt
            && self.flow_button.is_none()
            && self.spell.is_none()
    }

    pub(crate) fn diagnostic_eligible(&self) -> bool {
        self.safe_capture_surface()
            && match self.screen.as_str() {
                "battle" => self
                    .wave
                    .zip(self.turn)
                    .is_some_and(|(w, t)| w > 0 && t >= u32::from(w)),
                "cards" => self.picks <= 2 && self.cards.iter().any(Option::is_some),
                "loot" => self.loot.is_some(),
                _ => false,
            }
    }

    pub(crate) fn loot_capture_eligible(&self) -> bool {
        self.screen == "loot"
            && !self.screen_overlap
            && (self.loot.is_some() != self.loot_page.is_some())
            && self.geometry.window != 0
    }

    pub fn can_cast_master(&self, slot: u8) -> bool {
        self.master_open == Some(true)
            && (1..=3).contains(&slot)
            && self.master_ready.contains(&slot)
            && !self.master_spent.contains(&slot)
    }

    pub fn visible_enemy(&self, slot: u8) -> bool {
        (1..=6).contains(&slot)
            && self.enemies.contains(&slot)
            && self
                .enemy_target
                .is_some_and(|n| (1..=6).contains(&n) && self.enemies.contains(&n))
    }
}
struct LootScreenshot {
    frame_id: u64,
    image: LootImage,
}

enum LootImage {
    Original(Vec<u8>),
    GameArea {
        png: Vec<u8>,
        pixels: [u32; 2],
        rect: [u32; 4],
    },
    Calibrated(CalibratedLoot),
}

pub struct Vision {
    loot_png: Option<LootScreenshot>,
    pub(crate) capture_bond: bool,
    pub(crate) bond_png: Option<(u64, Vec<u8>)>,
    pub(crate) capture_diagnostics: bool,
    pub(crate) diagnostic_png: Option<(u64, Vec<u8>)>,
    pub(crate) screen_movie: Option<crate::session::recording::ScreenMovie>,
    pub(crate) recognition_area: Option<crate::session::recognition_area::Publisher>,
    requests: mpsc::SyncSender<(Frame, Catalog, u64)>,
    replies: mpsc::Receiver<Result<crate::native_vision::Analysis>>,
    cancel: Arc<AtomicBool>,
}
impl Vision {
    pub fn open() -> Result<Self> {
        Self::with_cancel(Arc::default())
    }

    pub fn with_cancel(cancel: Arc<AtomicBool>) -> Result<Self> {
        Self::with_reader(cancel, crate::native_vision::LiveReader::default)
    }

    pub(crate) fn for_snapshot(cancel: Arc<AtomicBool>) -> Result<Self> {
        Self::with_reader(cancel, crate::native_vision::LiveReader::for_snapshot)
    }

    fn with_reader(
        cancel: Arc<AtomicBool>,
        make_reader: fn() -> crate::native_vision::LiveReader,
    ) -> Result<Self> {
        let (requests, rx) = mpsc::sync_channel(1);
        let (tx, replies) = mpsc::channel();
        std::thread::Builder::new()
            .name("vision".into())
            .spawn(move || {
                let mut reader = make_reader();
                let mut last_epoch = 0;
                for (frame, catalog, epoch) in rx {
                    if epoch != last_epoch {
                        reader.reset_observation_history();
                        last_epoch = epoch;
                    }
                    if tx.send(reader.observe_with_loot(&frame, &catalog)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            loot_png: None,
            capture_bond: false,
            bond_png: None,
            capture_diagnostics: false,
            diagnostic_png: None,
            screen_movie: None,
            recognition_area: None,
            requests,
            replies,
            cancel,
        })
    }

    pub(crate) fn observation_gap(&mut self) {
        if let Some(area) = &mut self.recognition_area {
            area.clear();
        }
        if let Some(movie) = &mut self.screen_movie {
            movie.gap(Instant::now());
        }
    }

    pub(crate) fn observe_live(
        &mut self,
        frame: &Frame,
        catalog: &Catalog,
        collect_clip: bool,
        epoch: u64,
    ) -> Result<Observation> {
        let captured_at = self.recognition_area.as_ref().map(|_| SystemTime::now());
        let mut checks = Vec::new();
        let result = self.observe_with_checks(frame, catalog, &mut checks, epoch);
        if let Some((area, captured_at)) = self.recognition_area.as_mut().zip(captured_at) {
            match &result {
                Ok(observation) => area.observe(observation, captured_at, collect_clip, checks),
                Err(_) => area.clear(),
            }
        }
        if let Some(movie) = &mut self.screen_movie {
            let now = Instant::now();
            match &result {
                Ok(observation) => movie.observe(frame, observation, now, collect_clip),
                Err(_) => movie.gap(now),
            }
        }
        result
    }

    pub fn observe(&mut self, frame: &Frame, catalog: &Catalog) -> Result<Observation> {
        self.observe_with_checks(frame, catalog, &mut Vec::new(), 0)
    }

    fn observe_with_checks(
        &mut self,
        frame: &Frame,
        catalog: &Catalog,
        checks: &mut Vec<crate::native_vision::AnchorCheck>,
        epoch: u64,
    ) -> Result<Observation> {
        self.loot_png = None;
        self.bond_png = None;
        self.diagnostic_png = None;
        ensure!(!self.cancel.load(Ordering::SeqCst), "手動停止");
        self.requests
            .try_send((frame.clone(), catalog.clone(), epoch))
            .map_err(|_| anyhow::anyhow!("画像認識を開始できません"))?;
        let start = Instant::now();
        let (mut obs, calibrated_loot, anchors) = loop {
            ensure!(!self.cancel.load(Ordering::SeqCst), "手動停止");
            ensure!(
                start.elapsed() < Duration::from_secs(120),
                "画像認識タイムアウト"
            );
            match self.replies.recv_timeout(Duration::from_millis(100)) {
                Ok(result) => break result?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => bail!("画像認識が終了しました"),
            }
        };
        ensure!(!self.cancel.load(Ordering::SeqCst), "手動停止");
        ensure!(obs.id == frame.id, "stale frame");
        obs.pause_epoch = epoch;
        *checks = anchors;
        obs.filter_ready_skills(catalog);
        if let Some(loot) = catalog.loot.as_ref().filter(|loot| loot.save_png)
            && obs.loot_capture_eligible()
        {
            let image = match loot.png_format {
                LootPngFormat::Original => LootImage::Original(frame.png.clone()),
                LootPngFormat::GameArea => {
                    let mut rect = obs.geometry.rect;
                    if let Some(origins) = &obs.capture_origins {
                        // Loot recognition uses the card-centered game area.
                        rect[0] = origins.cards;
                    }
                    LootImage::GameArea {
                        png: frame.png.clone(),
                        pixels: frame.geometry.pixels,
                        rect,
                    }
                }
                LootPngFormat::Calibrated => LootImage::Calibrated(
                    calibrated_loot.context("照合した戦利品の認識画像がありません")?,
                ),
            };
            self.loot_png = Some(LootScreenshot {
                frame_id: frame.id,
                image,
            });
        }
        if self.capture_bond && obs.bond_capture_label().is_some() {
            self.bond_png = Some((frame.id, frame.png.clone()));
        }
        if self.capture_diagnostics
            && frame.png.len() <= MAX_DIAGNOSTIC_FRAME_BYTES
            && obs.diagnostic_eligible()
        {
            self.diagnostic_png = Some((frame.id, frame.png.clone()));
        }
        Ok(obs)
    }

    pub(crate) fn loot_screenshot(&self, frame_id: u64) -> Result<Cow<'_, [u8]>> {
        let screenshot = self
            .loot_png
            .as_ref()
            .filter(|image| image.frame_id == frame_id)
            .context("照合した戦利品画像がありません")?;
        match &screenshot.image {
            LootImage::Original(png) => Ok(Cow::Borrowed(png)),
            LootImage::GameArea { png, pixels, rect } => {
                crate::native_vision::crop_png(png, *pixels, *rect).map(Cow::Owned)
            }
            LootImage::Calibrated(image) => image.png().map(Cow::Owned),
        }
    }
}

impl Observation {
    fn filter_ready_skills(&mut self, catalog: &Catalog) {
        // Animated borders can hide unused icons. Keep every cooldown and
        // every planned skill in the three-frame pre-tap comparison.
        if catalog.battle_templates.is_some()
            && matches!(self.screen.as_str(), "battle" | "battle_unread")
            && !catalog.planned_skills.is_empty()
        {
            self.ready
                .retain(|key| catalog.planned_skills.contains(key));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_during_recognition_discards_reply() {
        let (requests, rx) = mpsc::sync_channel(1);
        let (tx, replies) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut reader = Vision {
            requests,
            replies,
            cancel: cancel.clone(),
            loot_png: None,
            capture_bond: false,
            bond_png: None,
            capture_diagnostics: false,
            diagnostic_png: None,
            screen_movie: None,
            recognition_area: None,
        };
        let worker = std::thread::spawn(move || {
            let (frame, _, _) = rx.recv().unwrap();
            cancel.store(true, Ordering::SeqCst);
            tx.send(Ok((
                Observation {
                    id: frame.id,
                    ..Default::default()
                },
                None,
                Vec::new(),
            )))
            .unwrap();
        });
        let result = reader.observe(&Frame::default(), &Catalog::default());
        worker.join().unwrap();
        assert_eq!(result.unwrap_err().to_string(), "手動停止");
    }

    #[test]
    fn recognized_command_cards_feed_the_movie_without_diagnostic_saves() -> Result<()> {
        let png = std::fs::read(
            ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/battle/cards/jp_command.png",
        )?;
        let decoder = png::Decoder::new(std::io::Cursor::new(&png)).read_info()?;
        let size = [decoder.info().width, decoder.info().height];
        let mut frame = Frame {
            id: 1,
            geometry: crate::mirror::Geometry {
                window: 2,
                points_size: size,
                pixels: size,
                ..Default::default()
            },
            png,
        };
        let mut vision = Vision::open()?;
        let root = tempfile::tempdir()?;
        vision.screen_movie = Some(crate::session::recording::ScreenMovie::default());
        for id in [1, 2] {
            frame.id = id;
            assert_eq!(
                vision
                    .observe_live(&frame, &Catalog::default(), true, 0)?
                    .screen,
                "cards"
            );
        }
        let path = vision
            .screen_movie
            .take()
            .unwrap()
            .finish(root.path())?
            .remove(0);
        let file = std::io::BufReader::new(std::fs::File::open(path)?);
        assert!(png::Decoder::new(file).read_info()?.info().is_animated());
        assert!(!root.path().join("diagnostics").exists());
        Ok(())
    }

    #[test]
    fn only_unplanned_ready_icons_can_flicker() {
        let catalog = Catalog {
            battle_templates: Some("battle".into()),
            planned_skills: [1, 3, 5, 8, 9].into(),
            ..Default::default()
        };
        let mut a = Observation {
            screen: "battle".into(),
            ready: vec![3, 7, 8, 9],
            spent: vec![1, 5],
            ..Default::default()
        };
        let mut b = a.clone();
        b.ready = vec![3, 8, 9];
        a.filter_ready_skills(&catalog);
        assert_eq!(a, b);
        b.ready.pop();
        b.filter_ready_skills(&catalog);
        assert_ne!(a, b);
        b = a.clone();
        b.spent.push(7);
        b.filter_ready_skills(&catalog);
        assert_ne!(a, b);
    }
}
