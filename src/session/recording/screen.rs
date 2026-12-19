//! A clip of sampled observations, with no capture or input path of its own.
use super::{check_directory, create_private_directory};
use crate::{
    config::{RecordScope, RecordWindow},
    mirror::Geometry,
    native_vision::recording_rgb,
    vision::{Frame, MAX_DIAGNOSTIC_FRAME_BYTES, Observation},
};
use anyhow::{Context, Result};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::mpsc::{SyncSender, sync_channel},
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(crate) const SIZE: [usize; 2] = [320, 180];
pub(crate) const FRAME_MS: u16 = 250;
pub(crate) const MAX_FRAMES: usize = 240;
// A full-run recording is written as one file a minute and ends after an hour.
// Besides the current minute, at most one waits and one is being written.
pub(crate) const RUN_FILES: usize = 60;
const PROOF_AGE: Duration = Duration::from_secs(2);

#[derive(PartialEq, Eq)]
enum Screen {
    Battle(u8, u32),
    Cards,
    SkillAnimation(u8, u32),
    Run(String),
}

#[derive(PartialEq, Eq)]
struct View {
    screen: Screen,
    window: u32,
    pixels: [u32; 2],
    crop: [u32; 4],
}

impl View {
    fn read(o: &Observation, scope: RecordScope) -> Option<Self> {
        let counts = || {
            o.wave
                .zip(o.turn)
                .filter(|&(w, t)| w > 0 && t >= u32::from(w))
        };
        let mut crop = o.geometry.rect;
        let screen = if scope == RecordScope::Run {
            if o.screen_overlap || !identified(&o.screen) {
                return None;
            }
            Screen::Run(o.screen.clone())
        } else {
            if !o.safe_capture_surface()
                || o.skill_choice.is_some()
                || o.skill_target.is_some()
                || o.order_change.is_some()
            {
                return None;
            }
            let screen = match o.screen.as_str() {
                "battle" => {
                    let (wave, turn) = counts()?;
                    Screen::Battle(wave, turn)
                }
                "cards" if o.picks <= 2 && o.cards.iter().any(Option::is_some) => Screen::Cards,
                "skill_animation" if o.capture_origins.is_some() => {
                    let (wave, turn) = counts()?;
                    Screen::SkillAnimation(wave, turn)
                }
                _ => return None,
            };
            if let Some(origins) = &o.capture_origins {
                crop[0] = match screen {
                    Screen::Cards => origins.cards,
                    _ => origins.skills,
                };
            }
            screen
        };
        let [_, _, w, h] = crop.map(u64::from);
        ((w * 9).abs_diff(h * 16) <= 16)
            .then(|| Self::bounded(screen, &o.geometry, crop, o.mirror_canvas))
            .flatten()
    }

    fn bounded(
        screen: Screen,
        geometry: &Geometry,
        crop: [u32; 4],
        canvas: Option<[u32; 4]>,
    ) -> Option<Self> {
        let [x, y, w, h] = crop.map(u64::from);
        let [outer_x, outer_y, outer_w, outer_h] = canvas
            .unwrap_or([0, 0, geometry.pixels[0], geometry.pixels[1]])
            .map(u64::from);
        (geometry.window != 0
            && w > h
            && h > 0
            && x >= outer_x
            && y >= outer_y
            && x + w <= outer_x + outer_w
            && y + h <= outer_y + outer_h)
            .then_some(Self {
                screen,
                window: geometry.window,
                pixels: geometry.pixels,
                crop,
            })
    }
}

/// A full run covers every screen the recognizer names. Screens it could not
/// name, including another app in the mirror, are recorded as black.
fn identified(screen: &str) -> bool {
    !matches!(screen, "" | "unknown" | "loading") && !screen.ends_with("_uncertain")
}

struct Witness {
    id: u64,
    time: Instant,
    view: View,
}

struct Sample {
    slot: usize,
    rgb: Vec<u8>,
}

/// Finished minutes of a full-run recording. The input loop only hands them
/// over. It never waits for the disk, even when the writer falls behind.
struct Files {
    stamp: u64,
    queue: SyncSender<Minute>,
    writer: JoinHandle<Vec<Result<PathBuf>>>,
    skipped: usize,
}

struct Minute {
    prefix: String,
    samples: VecDeque<Sample>,
    first: usize,
    last: usize,
}

impl Files {
    fn open(root: &Path) -> std::io::Result<Self> {
        let root = root.to_path_buf();
        let (queue, minutes) = sync_channel::<Minute>(1);
        let writer = std::thread::Builder::new()
            .name("recording".into())
            .spawn(move || {
                minutes
                    .into_iter()
                    .map(|m| write_movie(&root, &m.prefix, m.samples, m.first, m.last))
                    .collect()
            })?;
        Ok(Self {
            stamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |age| age.as_secs()),
            queue,
            writer,
            skipped: 0,
        })
    }

    fn close(self, last: Option<Minute>) -> Vec<Result<PathBuf>> {
        if let Some(minute) = last {
            // A failed send means the writer ended early, which join reports.
            let _ = self.queue.send(minute);
        }
        drop(self.queue);
        let mut files = self
            .writer
            .join()
            .unwrap_or_else(|_| vec![Err(anyhow::anyhow!("録画の書き出しが中断しました"))]);
        if self.skipped > 0 {
            files.push(Err(anyhow::anyhow!(
                "書き出しが間に合わず {}分を保存できませんでした",
                self.skipped
            )));
        }
        files
    }
}

#[derive(Default)]
pub(crate) struct ScreenMovie {
    first: Option<Instant>,
    last_slot: usize,
    previous: Option<Witness>,
    samples: VecDeque<Sample>,
    latest: bool,
    first_slot: usize,
    run: Option<Files>,
    ended: bool,
}

impl ScreenMovie {
    pub(crate) fn new(window: RecordWindow, scope: RecordScope, root: &Path) -> Self {
        if scope == RecordScope::Run {
            return Self::full_run(root);
        }
        Self {
            latest: window == RecordWindow::Latest,
            ..Self::default()
        }
    }

    pub(crate) fn full_run(root: &Path) -> Self {
        let run = Files::open(root)
            .inspect_err(|error| eprintln!("ゲーム画面の録画を開始できません {error}"))
            .ok();
        Self {
            ended: run.is_none(),
            run,
            ..Self::default()
        }
    }

    fn slot(&mut self, now: Instant) -> usize {
        let slot = self.first.map_or(0, |start| {
            (now.saturating_duration_since(start).as_millis() / u128::from(FRAME_MS))
                .min((usize::MAX - 1) as u128) as usize
        });
        if self.run.is_some() {
            if slot >= self.first_slot + MAX_FRAMES {
                self.last_slot = self.first_slot + MAX_FRAMES - 1;
                self.rotate();
                self.first_slot = slot - slot % MAX_FRAMES;
            }
            // Clamping at the end makes every later frame fall outside the window.
            self.last_slot = slot.min(RUN_FILES * MAX_FRAMES - 1);
        } else if self.latest {
            self.last_slot = slot.max(self.last_slot);
            self.first_slot = (self.last_slot + 1).saturating_sub(MAX_FRAMES);
            while self
                .samples
                .front()
                .is_some_and(|s| s.slot < self.first_slot)
            {
                self.samples.pop_front();
            }
        } else {
            self.last_slot = slot.min(MAX_FRAMES - 1);
        }
        slot
    }

    fn minute(&mut self) -> Option<Minute> {
        let stamp = self.run.as_ref()?.stamp;
        let samples = std::mem::take(&mut self.samples);
        (!samples.is_empty()).then(|| Minute {
            prefix: format!(".screen-{stamp}-{:02}-", self.first_slot / MAX_FRAMES + 1),
            samples,
            first: self.first_slot,
            last: self.last_slot,
        })
    }

    fn rotate(&mut self) {
        let Some(minute) = self.minute() else { return };
        if let Some(files) = &mut self.run
            && files.queue.try_send(minute).is_err()
        {
            files.skipped += 1;
        }
    }

    pub(crate) fn gap(&mut self, now: Instant) {
        self.slot(now);
        self.previous = None;
    }

    pub(crate) fn observe(
        &mut self,
        frame: &Frame,
        observation: &Observation,
        now: Instant,
        collect: bool,
    ) {
        let scope = if self.run.is_some() {
            RecordScope::Run
        } else {
            RecordScope::Battle
        };
        let view = View::read(observation, scope).filter(|_| frame.id == observation.id);
        self.witness(frame, view, now, collect);
    }

    /// A registered panel outside farming, such as a summon or enhancement.
    /// Only full-run recordings accept these screens.
    pub(crate) fn observe_panel(
        &mut self,
        frame: &Frame,
        screen: &str,
        crop: [u32; 4],
        now: Instant,
        collect: bool,
    ) {
        let view = self
            .run
            .as_ref()
            .and_then(|_| View::bounded(Screen::Run(screen.into()), &frame.geometry, crop, None));
        self.witness(frame, view, now, collect);
    }

    fn witness(&mut self, frame: &Frame, view: Option<View>, now: Instant, collect: bool) {
        let slot = self.slot(now);
        if self.ended || slot < self.first_slot || slot > self.last_slot {
            return;
        }
        let current = view.filter(|view| {
            frame.geometry.window == view.window
                && frame.geometry.pixels == view.pixels
                && !frame.png.is_empty()
                && frame.png.len() <= MAX_DIAGNOSTIC_FRAME_BYTES
        });
        let previous = std::mem::replace(
            &mut self.previous,
            current.map(|view| Witness {
                id: frame.id,
                time: now,
                view,
            }),
        );
        let (Some(previous), Some(current)) = (previous, &self.previous) else {
            return;
        };
        if !collect
            || current.id <= previous.id
            || current.view != previous.view
            || now.saturating_duration_since(previous.time) > PROOF_AGE
            || self
                .samples
                .back()
                .is_some_and(|sample| slot <= sample.slot)
        {
            return;
        }
        let Ok(rgb) = fitted(&frame.png, &current.view) else {
            self.previous = None;
            return;
        };
        self.first.get_or_insert(now);
        self.samples.push_back(Sample { slot, rgb });
    }

    /// Write what remains and tell the operator where every clip went.
    pub(crate) fn report(self, root: &Path) {
        for file in self.clips(root, Instant::now()) {
            match file {
                Ok(path) => eprintln!("ゲーム画面の録画 {}", path.display()),
                Err(error) => eprintln!("ゲーム画面の録画を保存できません {error:#}"),
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn finish(self, root: &Path) -> Result<Vec<PathBuf>> {
        self.clips(root, Instant::now()).into_iter().collect()
    }

    fn clips(mut self, root: &Path, stopped: Instant) -> Vec<Result<PathBuf>> {
        if self.latest {
            self.slot(stopped);
        }
        let last = self.minute();
        if let Some(files) = self.run.take() {
            return files.close(last);
        }
        if self.samples.is_empty() {
            return Vec::new();
        }
        vec![write_movie(
            root,
            ".screen-",
            self.samples,
            self.first_slot,
            self.last_slot,
        )]
    }
}

/// Scale the game area into the clip without distorting a wider phone window.
fn fitted(png: &[u8], view: &View) -> Result<Vec<u8>> {
    let [w, h] = [view.crop[2], view.crop[3]].map(|n| n as usize);
    let size = if (w * 9).abs_diff(h * 16) <= 16 {
        SIZE
    } else if w * SIZE[1] > h * SIZE[0] {
        [SIZE[0], (h * SIZE[0] / w).max(1)]
    } else {
        [(w * SIZE[1] / h).max(1), SIZE[1]]
    };
    let rgb = recording_rgb(png, view.pixels, view.crop, size)?;
    if size == SIZE {
        return Ok(rgb);
    }
    let mut canvas = vec![0; SIZE[0] * SIZE[1] * 3];
    let [left, top] = [(SIZE[0] - size[0]) / 2, (SIZE[1] - size[1]) / 2];
    for (y, row) in rgb.chunks_exact(size[0] * 3).enumerate() {
        let start = ((top + y) * SIZE[0] + left) * 3;
        canvas[start..start + row.len()].copy_from_slice(row);
    }
    Ok(canvas)
}

fn write_movie(
    root: &Path,
    prefix: &str,
    samples: VecDeque<Sample>,
    first: usize,
    last: usize,
) -> Result<PathBuf> {
    check_directory(root, false)?;
    let directory = root.join("recordings");
    create_private_directory(&directory)?;
    let mut scratch = tempfile::Builder::new()
        .prefix(prefix)
        .tempfile_in(&directory)?;
    {
        let [width, height] = SIZE.map(|n| n as u32);
        let mut encoder = png::Encoder::new(scratch.as_file_mut(), width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_animated((last + 1 - first) as u32, 1)?;
        encoder.set_frame_delay(FRAME_MS, 1000)?;
        let mut writer = encoder.write_header()?;
        let black = vec![0; SIZE[0] * SIZE[1] * 3];
        let mut samples = samples.into_iter().peekable();
        for slot in first..=last {
            if samples.peek().is_some_and(|sample| sample.slot == slot) {
                writer.write_image_data(&samples.next().unwrap().rgb)?;
            } else {
                writer.write_image_data(&black)?;
            }
        }
        writer.finish()?;
    }
    check_directory(&directory, true)?;
    let name = scratch
        .path()
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix('.'))
        .context("録画ファイル名が不正です")?;
    let path = directory.join(format!("{name}.apng"));
    scratch
        .persist_noclobber(&path)
        .context("録画を保存できません")?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Color;
    use std::{
        fs,
        io::BufReader,
        os::unix::fs::{PermissionsExt, symlink},
    };

    fn feed(
        movie: &mut ScreenMovie,
        now: Instant,
        id: u64,
        screen: &str,
        color: [u8; 4],
        alter: impl FnOnce(&mut Observation),
    ) {
        let geometry = Geometry {
            window: 7,
            points_size: [64, 36],
            pixels: [64, 36],
            rect: [8, 4, 32, 18],
            ..Default::default()
        };
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 64, 36);
        encoder.set_color(png::ColorType::Rgba);
        let data: Vec<u8> = (0..64 * 36)
            .flat_map(|i| {
                if (8..40).contains(&(i % 64)) && (4..22).contains(&(i / 64)) {
                    color
                } else {
                    [213, 17, 15, 255]
                }
            })
            .collect();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&data).unwrap();
        writer.finish().unwrap();
        let mut observation = Observation {
            id,
            screen: screen.into(),
            wave: Some(1),
            turn: Some(1),
            cards: [Some(Color::Arts); 5],
            geometry: geometry.clone(),
            ..Default::default()
        };
        alter(&mut observation);
        movie.observe(&Frame { id, geometry, png }, &observation, now, true);
    }

    #[test]
    fn clip_contains_only_confirmed_game_crops_and_blank_gaps() {
        let temp = tempfile::tempdir().unwrap();
        let mut movie = ScreenMovie::default();
        let now = Instant::now();
        let mut sample = |elapsed, id, screen, color| {
            feed(
                &mut movie,
                now + Duration::from_millis(elapsed),
                id,
                screen,
                color,
                |_| {},
            );
        };
        sample(0, 1, "battle", [255, 13, 13, 255]); // First sighting.
        sample(20, 2, "battle", [0, 251, 0, 255]);
        sample(270, 3, "support", [0, 0, 255, 255]); // Sensitive screen.
        sample(280, 4, "battle", [0, 0, 255, 255]); // Fresh proof required after a gap.
        sample(520, 5, "cards", [0, 0, 255, 255]); // Fresh proof required after a change.
        sample(770, 6, "cards", [0, 51, 200, 127]);
        sample(1_020, 7, "loot", [1, 205, 205, 255]);

        let path = movie.finish(temp.path()).unwrap().remove(0);
        assert_eq!(path.extension().unwrap(), "apng");
        for p in [&path, path.parent().unwrap()] {
            assert_eq!(fs::metadata(p).unwrap().permissions().mode() & 0o077, 0);
        }
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        let mut reader = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap()))
            .read_info()
            .unwrap();
        assert_eq!((reader.info().width, reader.info().height), (320, 180));
        assert_eq!(reader.info().animation_control.unwrap().num_frames, 5);
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        for expected in [[0, 251, 0], [0; 3], [0; 3], [0, 25, 99], [0; 3]] {
            let info = reader.next_frame(&mut pixels).unwrap();
            assert!(
                pixels[..info.buffer_size()]
                    .chunks_exact(3)
                    .all(|rgb| rgb == expected)
            );
            let timing = reader.info().frame_control.unwrap();
            assert_eq!((timing.delay_num, timing.delay_den), (250, 1000));
        }
    }

    #[test]
    fn run_scope_records_verified_game_screens_but_blanks_unreliable_frames() {
        let temp = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let mut movie = ScreenMovie::new(RecordWindow::First, RecordScope::Run, temp.path());
        // Support rows are deliberately permitted only by the opt-in run
        // scope.  They prove that the recording follows the run beyond battle.
        for (ms, id, screen, color) in [
            (0, 1, "support", [10, 140, 30, 255]),
            (10, 2, "support", [10, 140, 30, 255]),
            (270, 3, "unknown", [240, 20, 20, 255]),
            (280, 4, "unknown", [240, 20, 20, 255]),
            (520, 5, "refill", [25, 45, 220, 255]),
            (770, 6, "refill", [25, 45, 220, 255]),
        ] {
            feed(
                &mut movie,
                now + Duration::from_millis(ms),
                id,
                screen,
                color,
                |_| {},
            );
        }
        let path = movie.finish(temp.path()).unwrap().remove(0);
        let mut reader = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap()))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().animation_control.unwrap().num_frames, 4);
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        for expected in [[10, 140, 30], [0; 3], [0; 3], [25, 45, 220]] {
            let info = reader.next_frame(&mut pixels).unwrap();
            assert!(
                pixels[..info.buffer_size()]
                    .chunks_exact(3)
                    .all(|rgb| rgb == expected)
            );
        }
    }

    #[test]
    fn full_run_writes_a_file_a_minute_and_stops_after_an_hour() {
        let temp = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let mut movie = ScreenMovie::full_run(temp.path());
        // Minute 1, then minute 3 after a disconnect, then beyond the hour.
        for (id, ms) in [
            (1, 0),
            (2, 0),
            (3, 59_750),
            (4, 59_750),
            (5, 130_000),
            (6, 130_000),
            (7, 3_600_000),
            (8, 3_600_000),
            (9, 3_700_000),
            (10, 3_700_000),
        ] {
            // Minute 1 is on disk before the run ends.
            if id == 7 {
                let saved = temp.path().join("recordings");
                let waited = Instant::now();
                while !fs::read_dir(&saved).is_ok_and(|mut dir| {
                    dir.any(|f| f.unwrap().path().extension().is_some_and(|e| e == "apng"))
                }) {
                    assert!(waited.elapsed() < Duration::from_secs(20));
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            feed(
                &mut movie,
                now + Duration::from_millis(ms),
                id,
                "support",
                [0, 123, 0, 255],
                |_| {},
            );
        }
        let paths = movie.finish(temp.path()).unwrap();
        let frames: Vec<_> = paths
            .iter()
            .map(|path| {
                let file = BufReader::new(fs::File::open(path).unwrap());
                let reader = png::Decoder::new(file).read_info().unwrap();
                reader.info().animation_control.unwrap().num_frames
            })
            .collect();
        assert_eq!(frames, [240, 240]);
        for (path, part) in paths.iter().zip(["-01-", "-03-"]) {
            assert!(path.file_name().unwrap().to_str().unwrap().contains(part));
            assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o077, 0);
        }
    }

    #[test]
    fn a_stalled_writer_costs_a_minute_but_never_blocks_the_input_loop() {
        let temp = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let mut movie = ScreenMovie::full_run(temp.path());
        // Nobody reads this queue, so a blocking hand-over would hang here.
        let (queue, _stalled) = sync_channel(1);
        movie.run.as_mut().unwrap().queue = queue;
        for minute in 0..3 {
            for id in [1, 2] {
                feed(
                    &mut movie,
                    now + Duration::from_secs(minute * 60),
                    minute * 2 + id,
                    "party",
                    [0, 123, 0, 255],
                    |_| {},
                );
            }
        }
        // The check right before a tap may cross the boundary too.
        movie.gap(now + Duration::from_secs(180));
        assert_eq!(movie.run.as_ref().unwrap().skipped, 2);
        let files = movie.clips(temp.path(), now);
        assert_eq!(files.len(), 1);
        assert!(files[0].as_ref().unwrap_err().to_string().contains("2分"));
    }

    #[test]
    fn a_failed_minute_is_reported_and_later_minutes_are_still_saved() {
        let temp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let link = temp.path().join("recordings");
        symlink(outside.path(), &link).unwrap();
        let now = Instant::now();
        let mut movie = ScreenMovie::full_run(temp.path());
        for id in [1, 2] {
            feed(&mut movie, now, id, "party", [0, 123, 0, 255], |_| {});
        }
        let mut minute = movie.minute().unwrap();
        minute.last = minute.first;
        let retry = Minute {
            prefix: minute.prefix.clone(),
            samples: minute
                .samples
                .iter()
                .map(|s| Sample {
                    slot: s.slot,
                    rgb: s.rgb.clone(),
                })
                .collect(),
            ..minute
        };
        let files = movie.run.take().unwrap();
        files.queue.send(minute).unwrap();
        // The queue holds one minute, so accepting both of these proves that
        // the first one was attempted while the link was still there.
        for _ in 0..2 {
            files
                .queue
                .send(Minute {
                    prefix: ".screen-filler-".into(),
                    samples: VecDeque::new(),
                    first: 0,
                    last: 0,
                })
                .unwrap();
        }
        fs::remove_file(&link).unwrap();
        let saved = files.close(Some(retry));
        assert!(saved.first().unwrap().is_err());
        assert!(saved.last().unwrap().is_ok());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn wide_panels_are_letterboxed_and_rejected_by_battle_clips() {
        let temp = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let geometry = Geometry {
            window: 7,
            points_size: [64, 32],
            pixels: [64, 32],
            rect: [0, 0, 64, 32],
            ..Default::default()
        };
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 64, 32);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[90; 64 * 32 * 3]).unwrap();
        writer.finish().unwrap();
        for (mut movie, expected) in [
            (ScreenMovie::full_run(temp.path()), 1),
            (ScreenMovie::default(), 0),
        ] {
            for id in [1, 2] {
                let frame = Frame {
                    id,
                    geometry: geometry.clone(),
                    png: png.clone(),
                };
                movie.observe_panel(&frame, "summon", [0, 0, 64, 32], now, true);
            }
            let paths = movie.finish(temp.path()).unwrap();
            assert_eq!(paths.len(), expected);
            let Some(path) = paths.first() else { continue };
            let file = BufReader::new(fs::File::open(path).unwrap());
            let mut reader = png::Decoder::new(file).read_info().unwrap();
            let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut pixels).unwrap();
            let at = |x: usize, y: usize| pixels[(y * SIZE[0] + x) * 3];
            assert_eq!(
                [at(160, 9), at(160, 10), at(160, 169), at(160, 170)],
                [0, 90, 90, 0]
            );
        }
    }

    #[test]
    fn unconfirmed_stale_ambiguous_or_outside_crop_proofs_create_no_files() {
        let temp = tempfile::tempdir().unwrap();
        let mut movie = ScreenMovie::default();
        let now = Instant::now();
        let color = [200, 112, 60, 255];
        for id in [1, 1] {
            feed(&mut movie, now, id, "battle", color, |_| {});
        }
        movie.gap(now);
        feed(&mut movie, now, 2, "battle", color, |_| {});
        feed(
            &mut movie,
            now + Duration::from_secs(3),
            3,
            "battle",
            color,
            |_| {},
        );
        feed(&mut movie, now, 4, "battle", color, |o| {
            o.screen_overlap = true
        });
        for id in [5, 6] {
            feed(&mut movie, now, id, "battle", color, |o| {
                o.geometry.rect[0] = 50
            });
        }
        for id in [7, 8] {
            feed(&mut movie, now, id, "unknown", color, |_| {});
        }
        assert!(movie.finish(temp.path()).unwrap().is_empty());
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    }

    #[test]
    fn clip_stops_at_sixty_seconds_and_refuses_a_symlink_destination() {
        let temp = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let clips = || {
            let mut movie = ScreenMovie::default();
            for id in [1, 2] {
                feed(&mut movie, now, id, "battle", [0, 123, 0, 255], |_| {});
            }
            for id in [3, 4] {
                feed(
                    &mut movie,
                    now + Duration::from_secs(61),
                    id,
                    "battle",
                    [0, 0, 255, 255],
                    |_| {},
                );
            }
            movie
        };

        let target = tempfile::tempdir().unwrap();
        let link = temp.path().join("recordings");
        symlink(target.path(), &link).unwrap();
        assert!(clips().finish(temp.path()).is_err());
        assert_eq!(fs::read_dir(target.path()).unwrap().count(), 0);

        fs::remove_file(link).unwrap();
        let path = clips().finish(temp.path()).unwrap().remove(0);
        let second = clips().finish(temp.path()).unwrap().remove(0);
        assert_ne!(path, second);
        let reader = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap()))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().animation_control.unwrap().num_frames, 240);
    }
    #[test]
    fn latest_window_forgets_old_frames_and_preserves_gaps() {
        let temp = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let mut movie = ScreenMovie::new(RecordWindow::Latest, RecordScope::Battle, temp.path());
        for (ms, id) in [(0, 1), (10, 2), (510, 3), (60000, 4), (60260, 5)] {
            let color = if id < 4 {
                [212, 0, 0, 255]
            } else {
                [0, 123, 0, 255]
            };
            feed(
                &mut movie,
                now + Duration::from_millis(ms),
                id,
                "battle",
                color,
                |_| {},
            );
        }
        // Slots 0 and 1 have expired. Slot 240 needs a new witness after the gap.
        assert_eq!(
            movie.samples.iter().map(|s| s.slot).collect::<Vec<_>>(),
            [2, 241]
        );
        let path = movie.finish(temp.path()).unwrap().remove(0);
        let mut reader = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap()))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().animation_control.unwrap().num_frames, 240);
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        for i in 0..240 {
            reader.next_frame(&mut pixels).unwrap();
            let expected = match i {
                0 => [212, 0, 0],
                239 => [0, 123, 0],
                _ => [0; 3],
            };
            assert_eq!(&pixels[..3], &expected, "frame {i}");
        }
    }
    #[test]
    fn latest_window_advances_when_stopped_mid_wait_without_another_capture() {
        let temp = tempfile::tempdir().unwrap();
        let now = Instant::now();
        for seconds in [2, 62] {
            let mut movie =
                ScreenMovie::new(RecordWindow::Latest, RecordScope::Battle, temp.path());
            for id in [1, 2] {
                feed(&mut movie, now, id, "battle", [0, 123, 0, 255], |_| {});
            }
            let saved = movie
                .clips(temp.path(), now + Duration::from_secs(seconds))
                .into_iter()
                .collect::<Result<Vec<_>>>()
                .unwrap();
            if seconds == 62 {
                assert!(saved.is_empty());
            } else {
                let mut reader =
                    png::Decoder::new(BufReader::new(fs::File::open(&saved[0]).unwrap()))
                        .read_info()
                        .unwrap();
                assert_eq!(reader.info().animation_control.unwrap().num_frames, 9);
                let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
                for i in 0..9 {
                    reader.next_frame(&mut pixels).unwrap();
                    assert_eq!(&pixels[..3], if i == 0 { &[0, 123, 0] } else { &[0; 3] });
                }
            }
        }
    }
    #[test]
    fn latest_window_can_expire_during_disconnect_without_allocating_the_gap() {
        let temp = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let mut movie = ScreenMovie::new(RecordWindow::Latest, RecordScope::Battle, temp.path());
        for id in [1, 2] {
            feed(&mut movie, now, id, "battle", [0, 123, 0, 255], |_| {});
        }
        assert_eq!(movie.samples.len(), 1);
        movie.gap(now + Duration::from_secs(86400));
        assert!(movie.samples.is_empty());
        assert!(
            movie
                .finish(tempfile::tempdir().unwrap().path())
                .unwrap()
                .is_empty()
        );
    }
}
