//! A clip of sampled observations, with no capture or input path of its own.
use super::{check_directory, create_private_directory};
use crate::{
    native_vision::recording_rgb,
    vision::{Frame, MAX_DIAGNOSTIC_FRAME_BYTES, Observation},
};
use anyhow::{Context, Result};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const SIZE: [usize; 2] = [320, 180];
const FRAME_MS: u16 = 250;
const BATTLE_MAX_FRAMES: usize = 240;
// A full-run capture is deliberately finite.  At four samples a second this
// is two minutes, which bounds the in-memory uncompressed samples to about
// 80 MiB before the APNG is written.
const RUN_MAX_FRAMES: usize = 480;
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
    fn read(o: &Observation, scope: crate::config::RecordScope) -> Option<Self> {
        let is_battle = scope == crate::config::RecordScope::Battle;
        if (is_battle && !o.safe_capture_surface()) || (!is_battle && !Self::run_surface(o)) {
            return None;
        }
        let counts = || {
            o.wave
                .zip(o.turn)
                .filter(|&(w, t)| w > 0 && t >= u32::from(w))
        };
        let screen = if is_battle {
            if o.skill_choice.is_some() || o.skill_target.is_some() || o.order_change.is_some() {
                return None;
            }
            match o.screen.as_str() {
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
            }
        } else {
            Screen::Run(o.screen.clone())
        };
        let mut crop = o.geometry.rect;
        if is_battle && let Some(origins) = &o.capture_origins {
            crop[0] = match screen {
                Screen::Cards => origins.cards,
                _ => origins.skills,
            };
        }
        let [x, y, w, h] = crop.map(u64::from);
        let [outer_x, outer_y, outer_w, outer_h] = o
            .mirror_canvas
            .unwrap_or([0, 0, o.geometry.pixels[0], o.geometry.pixels[1]])
            .map(u64::from);
        (w > h
            && h > 0
            && (w * 9).abs_diff(h * 16) <= 16
            && x >= outer_x
            && y >= outer_y
            && x + w <= outer_x + outer_w
            && y + h <= outer_y + outer_h)
            .then_some(Self {
                screen,
                window: o.geometry.window,
                pixels: o.geometry.pixels,
                crop,
            })
    }

    /// Full-run recording never trusts an arbitrary desktop frame.  The
    /// recognizer must have identified one of the game states we drive, and
    /// the frame must still be a non-overlapped 16:9 mirror canvas.  This is
    /// intentionally less restrictive than `safe_capture_surface`: support
    /// and result screens have rows/buttons, but remain part of the game run.
    fn run_surface(o: &Observation) -> bool {
        if o.screen_overlap || o.geometry.window == 0 || !matches!(
            o.screen.as_str(),
            "support" | "party" | "quest_menu" | "quest_open" | "confirm" | "loading"
                | "battle" | "cards" | "skill_animation" | "skill_choice" | "target"
                | "order_change" | "enemy_clear" | "win" | "loot" | "bond_up"
                | "bond_reward" | "results" | "repeat" | "refill_top" | "refill"
                | "pod_confirm" | "continue" | "defeat" | "withdraw_end"
        ) {
            return false;
        }
        let [w, h] = o.geometry.pixels.map(u64::from);
        let [x, y, cw, ch] = o.geometry.rect.map(u64::from);
        let [outer_x, outer_y, outer_w, outer_h] = o
            .mirror_canvas
            .unwrap_or([0, 0, o.geometry.pixels[0], o.geometry.pixels[1]])
            .map(u64::from);
        w > h
            && h > 0
            && cw > ch
            && ch > 0
            && (cw * 9).abs_diff(ch * 16) <= 16
            && x >= outer_x
            && y >= outer_y
            && x + cw <= outer_x + outer_w
            && y + ch <= outer_y + outer_h
    }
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

pub(crate) struct ScreenMovie {
    first: Option<Instant>,
    last_slot: usize,
    previous: Option<Witness>,
    samples: std::collections::VecDeque<Sample>,
    latest: bool,
    first_slot: usize,
    scope: crate::config::RecordScope,
    max_frames: usize,
}

impl Default for ScreenMovie {
    fn default() -> Self {
        Self {
            first: None,
            last_slot: 0,
            previous: None,
            samples: std::collections::VecDeque::new(),
            latest: false,
            first_slot: 0,
            scope: crate::config::RecordScope::Battle,
            max_frames: BATTLE_MAX_FRAMES,
        }
    }
}

impl ScreenMovie {
    pub(crate) fn new(
        window: crate::config::RecordWindow,
        scope: crate::config::RecordScope,
    ) -> Self {
        Self {
            latest: window == crate::config::RecordWindow::Latest,
            scope,
            max_frames: if scope == crate::config::RecordScope::Run {
                RUN_MAX_FRAMES
            } else {
                BATTLE_MAX_FRAMES
            },
            ..Self::default()
        }
    }
    fn slot(&mut self, now: Instant) -> usize {
        let slot = self.first.map_or(0, |start| {
            (now.saturating_duration_since(start).as_millis() / u128::from(FRAME_MS))
                .min((usize::MAX - 1) as u128) as usize
        });
        if self.latest {
            self.last_slot = slot.max(self.last_slot);
            self.first_slot = (self.last_slot + 1).saturating_sub(self.max_frames);
            while self
                .samples
                .front()
                .is_some_and(|s| s.slot < self.first_slot)
            {
                self.samples.pop_front();
            }
        } else {
            self.last_slot = slot.min(self.max_frames - 1);
        }
        slot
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
        let slot = self.slot(now);
        if slot < self.first_slot || slot > self.last_slot {
            return;
        }
        let current = View::read(observation, self.scope).filter(|view| {
            frame.id == observation.id
                && frame.geometry.window == view.window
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
        let Ok(rgb) = recording_rgb(&frame.png, current.view.pixels, current.view.crop, SIZE)
        else {
            self.previous = None;
            return;
        };
        self.first.get_or_insert(now);
        self.samples.push_back(Sample { slot, rgb });
    }

    pub(crate) fn finish(self, root: &Path) -> Result<Option<PathBuf>> {
        self.finish_at(root, Instant::now())
    }

    fn finish_at(mut self, root: &Path, stopped: Instant) -> Result<Option<PathBuf>> {
        if self.latest {
            self.slot(stopped);
        }
        if self.samples.is_empty() {
            return Ok(None);
        }
        check_directory(root, false)?;
        let directory = root.join("recordings");
        create_private_directory(&directory)?;
        let mut scratch = tempfile::Builder::new()
            .prefix(".screen-")
            .tempfile_in(&directory)?;
        {
            let [width, height] = SIZE.map(|n| n as u32);
            let mut encoder = png::Encoder::new(scratch.as_file_mut(), width, height);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_animated((self.last_slot + 1 - self.first_slot) as u32, 1)?;
            encoder.set_frame_delay(FRAME_MS, 1000)?;
            let mut writer = encoder.write_header()?;
            let black = vec![0; SIZE[0] * SIZE[1] * 3];
            let mut samples = self.samples.into_iter().peekable();
            for slot in self.first_slot..=self.last_slot {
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
        Ok(Some(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Color, mirror::Geometry};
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

        let path = movie.finish(temp.path()).unwrap().unwrap();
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
        let mut movie = ScreenMovie::new(
            crate::config::RecordWindow::First,
            crate::config::RecordScope::Run,
        );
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
            feed(&mut movie, now + Duration::from_millis(ms), id, screen, color, |_| {});
        }
        let path = movie.finish(temp.path()).unwrap().unwrap();
        let mut reader = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap()))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().animation_control.unwrap().num_frames, 4);
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        for expected in [[10, 140, 30], [0; 3], [0; 3], [25, 45, 220]] {
            let info = reader.next_frame(&mut pixels).unwrap();
            assert!(pixels[..info.buffer_size()]
                .chunks_exact(3)
                .all(|rgb| rgb == expected));
        }
    }

    #[test]
    fn run_scope_is_bounded_to_two_minutes() {
        let temp = tempfile::tempdir().unwrap();
        let now = Instant::now();
        let mut movie = ScreenMovie::new(
            crate::config::RecordWindow::First,
            crate::config::RecordScope::Run,
        );
        for (id, seconds) in [(1, 0), (2, 0), (3, 121), (4, 121)] {
            feed(
                &mut movie,
                now + Duration::from_secs(seconds),
                id,
                "support",
                [0, 123, 0, 255],
                |_| {},
            );
        }
        let path = movie.finish(temp.path()).unwrap().unwrap();
        let reader = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap()))
            .read_info()
            .unwrap();
        assert_eq!(reader.info().animation_control.unwrap().num_frames, RUN_MAX_FRAMES as u32);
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
        assert!(movie.finish(temp.path()).unwrap().is_none());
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
        let path = clips().finish(temp.path()).unwrap().unwrap();
        let second = clips().finish(temp.path()).unwrap().unwrap();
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
        let mut movie = ScreenMovie::new(
            crate::config::RecordWindow::Latest,
            crate::config::RecordScope::Battle,
        );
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
        let path = movie.finish(temp.path()).unwrap().unwrap();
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
            let mut movie = ScreenMovie::new(
                crate::config::RecordWindow::Latest,
                crate::config::RecordScope::Battle,
            );
            for id in [1, 2] {
                feed(&mut movie, now, id, "battle", [0, 123, 0, 255], |_| {});
            }
            let saved = movie
                .finish_at(temp.path(), now + Duration::from_secs(seconds))
                .unwrap();
            if seconds == 62 {
                assert!(saved.is_none());
            } else {
                let mut reader =
                    png::Decoder::new(BufReader::new(fs::File::open(saved.unwrap()).unwrap()))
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
        let now = Instant::now();
        let mut movie = ScreenMovie::new(
            crate::config::RecordWindow::Latest,
            crate::config::RecordScope::Battle,
        );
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
                .is_none()
        );
    }
}
