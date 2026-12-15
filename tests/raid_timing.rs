use anyhow::{Context, Result};
use fgo::{
    config::{self, Color},
    journal::{Event, Journal},
    mirror::{CheckedIntent, Geometry},
    runner::Runner,
    session::{Device, drive, monitor_stop::Request},
    vision::{CaptureOrigins, Observation},
};
use std::{
    collections::VecDeque,
    path::Path,
    process::Command,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

const QUEST: &str = "\
version: 1
quest: fixture
party: fixture
runs: 2
mirrored: true
confirm_departure: true
support: {}
turns:
  - wave: 1
    actions: [{skill: {servant: 1, slot: 1}}]
  - wave: 2
    actions: []
";

fn config(seconds: u8) -> String {
    format!(
        "{QUEST}timing: {{raid_turn_delay_secs: {seconds}, wait_percent: 25, skill_ms: 0, card_ms: 0, before_cards_ms: 0, skip_skill: false, skip_clear: false}}\n"
    )
}

fn battle(wave: u8, turn: u32, skill_ready: bool) -> Observation {
    Observation {
        geometry: Geometry {
            window: 1,
            origin: [0, 0],
            points_size: [868, 440],
            pixels: [868, 440],
            rect: [98, 39, 697, 392],
        },
        capture_origins: Some(CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        }),
        screen: "battle".into(),
        wave: Some(wave),
        turn: Some(turn),
        master_open: Some(false),
        ready: if skill_ready { vec![1] } else { vec![] },
        spent: if skill_ready { vec![] } else { vec![1] },
        ..Default::default()
    }
}

fn cards(picks: u8) -> Observation {
    let hud = battle(1, 1, false);
    Observation {
        geometry: hud.geometry,
        capture_origins: hud.capture_origins,
        screen: "cards".into(),
        picks,
        cards: [Some(Color::Arts); 5],
        ..Default::default()
    }
}

struct Sequence {
    frames: VecDeque<Observation>,
    started: Instant,
    elapsed: Duration,
    id: u64,
    sent: Vec<(u64, Duration)>,
    stop_after: Option<Duration>,
}

impl Sequence {
    fn new(frames: impl IntoIterator<Item = Observation>) -> Self {
        Self {
            frames: frames.into_iter().collect(),
            started: Instant::now(),
            elapsed: Duration::ZERO,
            id: 0,
            sent: vec![],
            stop_after: None,
        }
    }
}

impl Device for Sequence {
    fn observe(&mut self) -> Result<Observation> {
        let mut frame = self.frames.pop_front().context("missing fixture frame")?;
        self.id += 1;
        frame.id = self.id;
        Ok(frame)
    }

    fn send(&mut self, input: CheckedIntent) -> Result<()> {
        let final_frame = self.observe()?;
        input.verify_latest(&final_frame)?;
        self.sent.push((final_frame.id, self.elapsed));
        Ok(())
    }

    fn now(&self) -> Instant {
        self.started + self.elapsed
    }

    fn pause(&mut self, time: Duration) {
        assert!(time <= Duration::from_millis(100));
        self.elapsed += time;
    }

    fn exhausted(&self) -> bool {
        self.frames.is_empty()
    }

    fn stop_request(&self) -> Result<Option<Request>> {
        Ok(self
            .stop_after
            .filter(|stop| self.elapsed >= *stop)
            .map(|_| Request::Immediate))
    }
}

fn ready(root: &Path, yaml: &str) -> Result<(Runner, Journal)> {
    let mut journal = Journal::open(root)?;
    let run = journal.start(Path::new("fixture.yaml"), "fixture")?;
    let mut runner = Runner::new(config::parse(yaml)?, run, None);
    runner.record(&mut journal, Event::Depart)?;
    runner.resume_turn_one(&battle(1, 1, true))?;
    Ok((runner, journal))
}

#[test]
fn applies_raid_delay_once_per_turn_without_scaling_profile_seconds() -> Result<()> {
    assert_eq!(config::parse(QUEST)?.timing.raid_turn_delay_secs, 0);
    assert!(config::parse(&config(61)).is_err());

    for (seconds, second_wave) in [(0, 2), (1, 2), (1, 1)] {
        let tmp = tempfile::tempdir()?;
        let yaml = config(seconds).replace("  - wave: 2", &format!("  - wave: {second_wave}"));
        let (mut runner, mut journal) = ready(tmp.path(), &yaml)?;
        let mut device = Sequence::new(
            std::iter::repeat_n(battle(1, 1, true), 3)
                .chain(std::iter::repeat_n(battle(1, 1, false), 3))
                .chain((0..3).flat_map(|n| std::iter::repeat_n(cards(n), 2)))
                .chain(std::iter::repeat_n(battle(second_wave, 2, false), 3)),
        );
        drive(
            &mut device,
            &mut runner,
            &mut journal,
            &AtomicBool::new(false),
        )?;
        // 450ms scaled to 25%, rounded up, plus the unscaled raid timer.
        let delay = Duration::from_secs(seconds.into()) + Duration::from_millis(113);
        assert_eq!(
            device.sent,
            [
                (3, delay),
                (6, delay),
                (8, delay),
                (10, delay),
                (12, delay),
                (15, delay * 2)
            ]
        );
    }
    Ok(())
}

#[test]
fn stops_during_wait_and_requires_a_fresh_matching_frame_before_sending() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (mut runner, mut journal) = ready(tmp.path(), &config(5))?;
    let mut device = Sequence::new([battle(1, 1, true)]);
    device.stop_after = Some(Duration::from_millis(100));
    let failed = drive(
        &mut device,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    );
    assert!(failed.unwrap_err().to_string().contains("手動停止"));
    assert_eq!((device.id, device.elapsed), (1, Duration::from_millis(100)));
    assert!(device.sent.is_empty());

    let tmp = tempfile::tempdir()?;
    let (mut runner, mut journal) = ready(tmp.path(), &config(1))?;
    let mut changed = battle(1, 1, true);
    changed.geometry.window = 2;
    let mut device = Sequence::new([battle(1, 1, true), changed]);
    assert!(
        drive(
            &mut device,
            &mut runner,
            &mut journal,
            &AtomicBool::new(false)
        )
        .is_err()
    );
    assert_eq!(
        (device.id, device.elapsed),
        (2, Duration::from_millis(1113))
    );
    assert!(device.sent.is_empty());
    Ok(())
}

#[test]
fn quest_notes_print_the_exact_parsed_text_offline() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("quest.yaml");
    let notes = "初回: 照合\n\n# 同じクエスト\n\n";
    let yaml = format!("{QUEST}notes: |+\n  初回: 照合\n\n  # 同じクエスト\n\n");
    std::fs::write(&path, &yaml)?;
    assert_eq!(config::parse(&yaml)?.notes, notes);
    let output = Command::new(env!("CARGO_BIN_EXE_fgo"))
        .args(["notes", "quest.yaml"])
        .current_dir(tmp.path())
        .output()?;
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(output.stdout, notes.as_bytes());
    assert!(output.stderr.is_empty());
    assert!(!tmp.path().join(".local").exists());
    Ok(())
}
