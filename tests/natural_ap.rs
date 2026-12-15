use anyhow::{Result, anyhow};
use fgo::{
    config::{Fruit, Quest, parse},
    journal::{Event, Journal},
    mirror::{CheckedIntent, Geometry},
    recovery::RepeatAp,
    runner::Runner,
    session::{Device, drive},
    vision::{CaptureOrigins, Observation},
};
use std::{
    collections::VecDeque,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

fn profile(wait_secs: u32, apples: bool) -> String {
    let apples = if apples {
        "[{type: bronze, limit: 3}]"
    } else {
        "[]"
    };
    format!(
        "version: 1
quest: a
party: p
mirrored: true
runs: unlimited
confirm_departure: true
ap_cost: 40
natural_ap_wait_secs: {wait_secs}
apples: {apples}
support: {{}}
turns: [{{wave: 1, actions: []}}]"
    )
}

fn frame(screen: &str) -> Observation {
    Observation {
        screen: screen.to_owned(),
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
        ..Default::default()
    }
}

fn repeat(current: u32) -> Observation {
    Observation {
        repeat_ap: Some(RepeatAp {
            current,
            cap: 160,
            cost: 40,
        }),
        ..frame("repeat")
    }
}

fn shortage() -> Observation {
    Observation {
        refill_close_at: Some([336. / 697., 336. / 392.]),
        bronze_required: Some(2),
        stock: [(Fruit::Bronze, 20)].into(),
        items: [(Fruit::Bronze, [191. / 697., 271. / 392.])].into(),
        ..frame("refill")
    }
}

struct SavedSequence<'a> {
    time: Instant,
    captures: VecDeque<(Observation, Duration)>,
    sequence: u64,
    taps: Vec<serde_json::Value>,
    approvals: u8,
    stop_during_poll: Option<&'a AtomicBool>,
}

impl SavedSequence<'_> {
    fn start() -> Self {
        Self::start_with(repeat(10), shortage())
    }

    fn start_with(repeat: Observation, shortage: Observation) -> Self {
        Self {
            time: Instant::now(),
            captures: std::iter::repeat_n((repeat, Duration::ZERO), 4)
                .chain(std::iter::repeat_n((shortage, Duration::ZERO), 3))
                .collect(),
            sequence: 0,
            taps: Vec::new(),
            approvals: 0,
            stop_during_poll: None,
        }
    }

    fn push(&mut self, frame: Observation, copies: usize, delay_secs: u64) {
        self.captures.extend(std::iter::repeat_n(
            (frame, Duration::from_secs(delay_secs)),
            copies,
        ));
    }
}

impl Device for SavedSequence<'_> {
    fn observe(&mut self) -> Result<Observation> {
        let (mut frame, delay) = self
            .captures
            .pop_front()
            .ok_or_else(|| anyhow!("capture missing"))?;
        self.time += delay;
        self.sequence += 1;
        frame.id = self.sequence;
        Ok(frame)
    }

    fn send(&mut self, input: CheckedIntent) -> Result<()> {
        input.verify_latest(&self.observe()?)?;
        self.taps.push(input.arguments().clone());
        Ok(())
    }

    fn accept_departure(&mut self, _: &Quest, _: u64) -> Result<()> {
        self.approvals += 1;
        Ok(())
    }

    fn now(&self) -> Instant {
        self.time
    }

    fn pause(&mut self, delay: Duration) {
        self.time += delay;
        if delay == Duration::from_secs(1)
            && let Some(cancel) = self.stop_during_poll
        {
            cancel.store(true, Ordering::SeqCst);
        }
    }

    fn exhausted(&self) -> bool {
        self.captures.is_empty()
    }
}

fn run(
    device: &mut SavedSequence,
    quest: &str,
    cancel: &AtomicBool,
) -> (Result<()>, fgo::journal::Run) {
    let tmp = tempfile::tempdir().unwrap();
    let mut journal = Journal::open(tmp.path()).unwrap();
    let run = journal.start(Path::new("quest"), "digest").unwrap();
    journal.apply(&run.id, Event::Depart).unwrap();
    let won = journal.apply(&run.id, Event::Victory).unwrap();
    let mut runner = Runner::new(parse(quest).unwrap(), won, None);
    runner.resume_results(&repeat(10)).unwrap();
    let result = drive(device, &mut runner, &mut journal, cancel);
    (result, journal.get(&run.id).unwrap())
}

#[test]
fn natural_ap_wait_retries_only_after_fresh_ap_and_departure_confirmation() {
    let mut device = SavedSequence::start();
    device.push(repeat(39), 1, 121);
    device.push(frame("repeat"), 1, 0);
    device.push(repeat(40), 4, 0);
    let (result, run) = run(&mut device, &profile(300, true), &AtomicBool::new(false));
    result.unwrap();
    assert_eq!(device.approvals, 2);
    assert_eq!(
        device.taps,
        [
            serde_json::json!({"x":544,"y":356}),
            serde_json::json!({"x":434,"y":375}),
            serde_json::json!({"x":544,"y":356}),
        ]
    );
    assert!(!run.active);
    assert_eq!(run.departure, 1);
    assert!(run.usage.counts.is_empty());
    assert_eq!(run.usage.pending, None);
    assert_eq!(run.usage.selection, None);
}

#[test]
fn timed_out_natural_ap_wait_respects_fruit_budget_and_positive_evidence() {
    for delay in [2, 3] {
        let mut device = SavedSequence::start();
        device.push(repeat(40), 3, delay);
        let (result, state) = run(&mut device, &profile(2, true), &AtomicBool::new(false));
        assert_eq!(result.unwrap_err().to_string(), "AP自然回復の待機上限");
        assert_eq!(device.taps.len(), 2);
        assert!(state.usage.counts.is_empty());
    }

    let mut device = SavedSequence::start();
    device.push(repeat(20), 1, 3);
    let (result, run_state) = run(&mut device, &profile(2, false), &AtomicBool::new(false));
    assert_eq!(result.unwrap_err().to_string(), "AP自然回復の待機上限");
    assert_eq!(device.taps.len(), 2);
    assert!(run_state.usage.counts.is_empty());

    let mut device = SavedSequence::start();
    device.push(repeat(20), 4, 3);
    device.push(shortage(), 3, 0);
    let (result, run_state) = run(&mut device, &profile(2, true), &AtomicBool::new(false));
    result.unwrap();
    assert_eq!(device.taps.len(), 4);
    assert_eq!(device.taps[2], device.taps[0]);
    assert_eq!(device.taps[3], serde_json::json!({"x":289,"y":310}));
    assert_eq!(run_state.usage.selection, Some(Fruit::Bronze));
    assert_eq!(run_state.usage.pending, None);
    assert!(run_state.usage.counts.is_empty());

    let mut device = SavedSequence::start();
    device.push(frame("repeat"), 1, 3);
    let (result, _) = run(&mut device, &profile(2, true), &AtomicBool::new(false));
    assert_eq!(result.unwrap_err().to_string(), "AP自然回復の待機上限");
    assert_eq!(device.taps.len(), 2);
}

#[test]
fn cancellation_or_changed_evidence_blocks_a_natural_ap_retry() {
    let cancel = AtomicBool::new(false);
    let mut device = SavedSequence::start();
    device.stop_during_poll = Some(&cancel);
    device.push(repeat(39), 1, 0);
    device.push(repeat(40), 4, 0);
    let (result, run_state) = run(&mut device, &profile(300, true), &cancel);
    assert_eq!(result.unwrap_err().to_string(), "手動停止");
    assert_eq!(device.taps.len(), 2);
    assert_eq!(run_state.usage.pending, None);

    let mut device = SavedSequence::start();
    device.push(repeat(40), 2, 0);
    device.push(repeat(39), 1, 0);
    let (result, _) = run(&mut device, &profile(300, true), &AtomicBool::new(false));
    assert!(result.unwrap_err().to_string().contains("repeat_ap"));
    assert_eq!(device.taps.len(), 2);

    let mut moved = repeat(40);
    moved.geometry.origin = [10, 0];
    let wrong_cap = Observation {
        repeat_ap: Some(RepeatAp {
            current: 40,
            cap: 142,
            cost: 40,
        }),
        ..repeat(40)
    };
    let wrong_cost = Observation {
        repeat_ap: Some(RepeatAp {
            current: 40,
            cap: 160,
            cost: 30,
        }),
        ..repeat(40)
    };
    for (changed, reason) in [
        (moved, "AP自然回復待機中に画面位置が変わりました"),
        (wrong_cap, "連続出撃画面のAP消費量・上限が不一致"),
        (wrong_cost, "連続出撃画面のAP消費量・上限が不一致"),
    ] {
        let mut device = SavedSequence::start();
        device.push(repeat(39), 1, 0);
        device.push(changed, 1, 0);
        let (result, _) = run(&mut device, &profile(300, true), &AtomicBool::new(false));
        assert_eq!(result.unwrap_err().to_string(), reason);
        assert_eq!(device.taps.len(), 2);
    }

    let no_close = Observation {
        refill_close_at: None,
        ..shortage()
    };
    let mut device = SavedSequence::start_with(repeat(10), no_close);
    let (result, _) = run(&mut device, &profile(300, true), &AtomicBool::new(false));
    assert_eq!(result.unwrap_err().to_string(), "AP回復の閉じるボタン不明");
    assert_eq!(device.taps.len(), 1);
}

#[test]
fn natural_ap_wait_requires_explicit_mirrored_cost_and_bounded_timeout() {
    let valid = profile(300, false);
    assert!(parse(&valid).is_ok());
    for invalid in [
        profile(0, false),
        profile(86_401, false),
        valid.replace("mirrored: true", "mirrored: false"),
        valid.replace("ap_cost: 40", "ap_cost: 0"),
        valid.replace("ap_cost: 40", "ap_cap: 39\nap_cost: 40"),
        valid.replace("ap_cost: 40\n", ""),
    ] {
        assert!(parse(&invalid).is_err(), "{invalid}");
    }
    assert!(
        parse(&valid.replace("natural_ap_wait_secs: 300\n", ""))
            .unwrap()
            .natural_ap_wait_secs
            .is_none()
    );
}

#[test]
#[ignore = "requires calibrated templates and private saved JP frames of the repeat and AP dialogs"]
fn saved_jp_frames_wait_without_purchasing_on_timeout() {
    use fgo::{
        catalog::Catalog,
        vision::{Frame, Vision},
    };
    use std::{env, fs, path::PathBuf};

    let samples = PathBuf::from(env::var_os("FGO_NATURAL_AP_REFERENCE_DIR").unwrap());
    let catalog = Catalog {
        mirrored: true,
        natural_ap_wait: true,
        templates: PathBuf::from(env::var_os("FGO_NATURAL_AP_TEMPLATES").unwrap()),
        ..Default::default()
    };
    let mut vision = Vision::open().unwrap();
    let mut observe = |name: &str| {
        let capture = Frame {
            png: fs::read(samples.join(name)).unwrap(),
            geometry: frame("").geometry,
            ..Default::default()
        };
        vision.observe(&capture, &catalog).unwrap()
    };
    let repeat = observe("ap-repeat.png");
    assert_eq!(
        repeat.repeat_ap,
        Some(RepeatAp {
            current: 10,
            cap: 142,
            cost: 40
        })
    );
    let top = observe("ap-low.png");
    assert_eq!(top.screen, "refill_top");
    for file in ["ap-lowbottom.png", "ap-silver.png"] {
        let other = observe(file);
        assert_eq!(other.refill_close_at.is_some(), file == "ap-lowbottom.png");
    }
    let mut device = SavedSequence::start_with(repeat.clone(), top);
    device.push(repeat, 1, 3);
    let (result, state) = run(&mut device, &profile(2, false), &AtomicBool::new(false));
    assert_eq!(result.unwrap_err().to_string(), "AP自然回復の待機上限");
    assert_eq!(
        device.taps,
        [
            serde_json::json!({"x":544,"y":356}),
            serde_json::json!({"x":434,"y":375}),
        ]
    );
    assert!(state.usage.counts.is_empty());
    assert_eq!(state.usage.pending, None);
}
