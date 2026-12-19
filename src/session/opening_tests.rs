//! #46: replay the saved battle frames through the real recognizer, drive
//! loop, pre-send checks and journal.
use super::{Device, drive};
use crate::{
    catalog::Catalog,
    config,
    journal::{Event, Journal},
    mirror::{CheckedIntent, Geometry},
    native_vision::opening_fixture::{Rgb, Scene, scene},
    runner::Runner,
    vision::{CaptureOrigins, Frame, Observation, Vision},
};
use anyhow::{Context, Result};
use std::{
    collections::VecDeque,
    path::Path,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

enum Step {
    Seen(Box<Observation>),
    Png(Frame),
}

/// Scripted screens before the battle, then saved PNGs read by the recognizer.
struct Replay {
    steps: VecDeque<Step>,
    vision: Vision,
    catalog: Catalog,
    sent: Vec<(String, serde_json::Value)>,
    now: Instant,
    pause: Duration,
    /// Each pause after the departure lasts this long, to reach the timeout.
    slow_after_start: Option<Duration>,
}

impl Device for Replay {
    fn observe(&mut self) -> Result<Observation> {
        match self.steps.pop_front().context("out of frames")? {
            Step::Seen(o) => Ok(*o),
            Step::Png(frame) => self.vision.observe(&frame, &self.catalog),
        }
    }
    fn send(&mut self, input: CheckedIntent) -> Result<()> {
        if input.description() == "Start" {
            self.pause = self.slow_after_start.unwrap_or(self.pause);
        }
        self.sent
            .push((input.description(), input.arguments().clone()));
        Ok(())
    }
    fn now(&self) -> Instant {
        self.now
    }
    // Stretch only the polling pause between frames (250 ms). Waits for the
    // feedback of an input come in chunks of at most 100 ms and keep their length.
    fn pause(&mut self, duration: Duration) {
        self.now += if duration >= Duration::from_millis(250) {
            duration.max(self.pause)
        } else {
            duration
        };
    }
    fn exhausted(&self) -> bool {
        self.steps.is_empty()
    }
}

const QUEST: &str = "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nconfirm_departure: false\nsupport: {mode: first, max_refreshes: 0}\nturns: [{wave: 1, actions: [{skill: {servant: 1, slot: 1}}]}]";

fn geometry() -> Geometry {
    Geometry {
        window: 1,
        origin: [0, 0],
        points_size: [868, 440],
        pixels: [868, 440],
        rect: [98, 39, 697, 392],
    }
}

/// The support list and party screen of `session::tests`, ids from 1.
fn departure() -> Vec<Step> {
    let origins = Some(CaptureOrigins {
        skills: 43,
        master: 117,
        cards: 86,
    });
    let support = |id: u64| Observation {
        id,
        screen: "support".into(),
        geometry: geometry(),
        capture_origins: origins.clone(),
        scroll_position: Some(96),
        rows: vec![crate::vision::Row {
            y: 0.41,
            fingerprint: Some("top".into()),
            header_pixels: vec![120u8; 64].into(),
            skills: [Some(10); 3],
            ..Default::default()
        }],
        ..Default::default()
    };
    let screen = |id: u64, name: &str| Observation {
        id,
        screen: name.into(),
        geometry: geometry(),
        capture_origins: origins.clone(),
        party_ok: true,
        ..Default::default()
    };
    vec![
        Step::Seen(Box::new(support(1))),
        Step::Seen(Box::new(support(2))),
        Step::Seen(Box::new(screen(3, "loading"))),
        Step::Seen(Box::new(screen(4, "party"))),
        Step::Seen(Box::new(screen(5, "party"))),
        Step::Seen(Box::new(screen(6, "loading"))),
    ]
}

fn png(id: u64, image: &Rgb) -> Step {
    Step::Png(Frame {
        id,
        png: image.png(),
        geometry: Geometry {
            pixels: [image.width as u32, image.height as u32],
            rect: [0, 0, image.width as u32, image.height as u32],
            ..geometry()
        },
    })
}

fn device(scene: &Scene, steps: Vec<Step>) -> Result<Replay> {
    Ok(Replay {
        steps: steps.into(),
        vision: Vision::open()?,
        catalog: Catalog {
            templates: scene.templates.path().into(),
            mirrored: true,
            ..Default::default()
        },
        sent: Vec::new(),
        now: Instant::now(),
        pause: Duration::ZERO,
        slow_after_start: None,
    })
}

/// A departure from the support list, then `frames` copies of `image`.
fn run_departure(scene: &Scene, image: &Rgb, frames: u64) -> Result<(Replay, Runner, Journal)> {
    let mut steps = departure();
    steps.extend((7..7 + frames).map(|id| png(id, image)));
    let mut device = device(scene, steps)?;
    let tmp = tempfile::tempdir()?;
    let mut journal = Journal::open(tmp.path())?;
    let run = journal.start(Path::new("q.yaml"), "digest")?;
    let mut runner = Runner::new(config::parse(QUEST)?, run, None);
    drive(
        &mut device,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    )?;
    Ok((device, runner, journal))
}

#[test]
fn a_recorded_departure_sends_the_first_skill_once_at_one_x_and_retina() -> Result<()> {
    let scene = scene();
    let (one_x, runner, _) = run_departure(&scene, &scene.live, 6)?;
    let intents: Vec<_> = one_x
        .sent
        .iter()
        .map(|(intent, _)| intent.as_str())
        .collect();
    assert_eq!(intents, ["PickFirst(0)", "Start", "Skill(1, 1)"]);
    assert_eq!((runner.run.departure, runner.run.wins), (1, 0));
    assert!(runner.run.active);
    let (retina, runner, _) = run_departure(&scene, &scene.live.retina(), 6)?;
    assert_eq!(retina.sent, one_x.sent, "the same taps at the same points");
    assert_eq!(runner.run.departure, 1);
    Ok(())
}

#[test]
fn a_settled_opening_sends_the_same_first_skill_without_the_tracking() -> Result<()> {
    // Main's calibrated Wave 1 reading settles terrain behind the digits.
    // The same plan follows, from the first battle frame on.
    let scene = scene();
    let (settled, runner, _) = run_departure(&scene, &scene.recovered, 4)?;
    let intents: Vec<_> = settled
        .sent
        .iter()
        .map(|(intent, _)| intent.as_str())
        .collect();
    assert_eq!(intents, ["PickFirst(0)", "Start", "Skill(1, 1)"]);
    assert_eq!(runner.run.departure, 1);
    let (unread, _, _) = run_departure(&scene, &scene.live, 6)?;
    assert_eq!(
        unread.sent, settled.sent,
        "the same taps at the same points"
    );
    Ok(())
}

#[test]
fn unread_battles_outside_a_recorded_departure_never_send() -> Result<()> {
    let scene = scene();
    let mut vision = Vision::open()?;
    let catalog = Catalog {
        templates: scene.templates.path().into(),
        mirrored: true,
        ..Default::default()
    };
    let Step::Png(frame) = png(1, &scene.live) else {
        unreachable!()
    };
    let unread = vision.observe(&frame, &catalog)?;
    assert_eq!(unread.screen, "battle_unread");
    // A new run started on the battle, as when only an image is given.
    let mut device = device(
        &scene,
        (1..=6)
            .map(|id| {
                Step::Seen(Box::new(Observation {
                    id,
                    ..unread.clone()
                }))
            })
            .collect(),
    )?;
    device.pause = Duration::from_secs(30);
    let tmp = tempfile::tempdir()?;
    let mut journal = Journal::open(tmp.path())?;
    let run = journal.start(Path::new("q.yaml"), "digest")?;
    let mut runner = Runner::new(config::parse(QUEST)?, run, None);
    let error = drive(
        &mut device,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    )
    .unwrap_err()
    .to_string();
    assert!(device.sent.is_empty());
    assert!(error.starts_with("[BATTLE_STAGE_UNREAD]"), "{error}");
    assert!(error.contains("出撃の直後ではない"), "{error}");
    assert_eq!(runner.run.departure, 0);

    // Resuming turn one or adopting a battle never infers the digits.
    let resumed = |j: &mut Journal| -> Result<Runner> {
        let run = j.start(Path::new("q.yaml"), "digest")?;
        j.apply(&run.id, Event::ReserveInitialSupport)?;
        j.apply(&run.id, Event::InitialSupportParty)?;
        let run = j.apply(&run.id, Event::Depart)?;
        Ok(Runner::new(config::parse(QUEST)?, run, None))
    };
    let tmp = tempfile::tempdir()?;
    let mut journal = Journal::open(tmp.path())?;
    let mut runner = resumed(&mut journal)?;
    let error = runner.resume_turn_one(&unread).unwrap_err().to_string();
    assert!(
        error.starts_with("[BATTLE_STAGE_UNREAD]") && error.contains("再開"),
        "{error}"
    );
    let before = journal.get(&runner.run.id)?;
    assert!(runner.recover_turn_one(&mut journal, &unread).is_err());
    assert_eq!(journal.get(&runner.run.id)?.departure, before.departure);
    let adopt = config::parse(&QUEST.replace("confirm_departure: false\n", ""))?;
    let error = Runner::verified_opening_takeover(&adopt, &unread)
        .err()
        .context("takeover must refuse unread digits")?
        .to_string();
    assert!(error.starts_with("[BATTLE_STAGE_UNREAD]"), "{error}");
    Ok(())
}

#[test]
fn a_changed_window_after_the_departure_sends_no_skill() -> Result<()> {
    let scene = scene();
    let mut steps = departure();
    steps.push(png(7, &scene.live));
    // The second frame of the opening comes from another window.
    let Step::Png(mut moved) = png(8, &scene.live) else {
        unreachable!()
    };
    moved.geometry.origin = [40, 0];
    steps.push(Step::Png(moved));
    steps.push(png(9, &scene.live));
    let mut device = device(&scene, steps)?;
    let tmp = tempfile::tempdir()?;
    let mut journal = Journal::open(tmp.path())?;
    let run = journal.start(Path::new("q.yaml"), "digest")?;
    let mut runner = Runner::new(config::parse(QUEST)?, run, None);
    drive(
        &mut device,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    )?;
    let intents: Vec<_> = device
        .sent
        .iter()
        .map(|(intent, _)| intent.as_str())
        .collect();
    assert_eq!(intents, ["PickFirst(0)", "Start"]);
    Ok(())
}

#[test]
fn an_unread_battle_continues_after_its_own_input() -> Result<()> {
    let scene = scene();
    let Step::Png(frame) = png(7, &scene.live) else {
        unreachable!()
    };
    let unread = Vision::open()?.observe(
        &frame,
        &Catalog {
            templates: scene.templates.path().into(),
            mirrored: true,
            ..Default::default()
        },
    )?;
    let battle = |id, ready: &[u8], spent: &[u8]| {
        Step::Seen(Box::new(Observation {
            id,
            ready: ready.to_vec(),
            spent: spent.to_vec(),
            ..unread.clone()
        }))
    };
    let mut steps = departure();
    steps.extend([
        battle(7, &[1, 2], &[]),
        battle(8, &[1, 2], &[]),
        battle(9, &[1, 2], &[]),
        battle(10, &[2], &[1]),
        battle(11, &[2], &[1]),
        battle(12, &[2], &[1]),
    ]);
    let mut device = device(&scene, steps)?;
    let tmp = tempfile::tempdir()?;
    let mut journal = Journal::open(tmp.path())?;
    let run = journal.start(Path::new("q.yaml"), "digest")?;
    let quest = QUEST.replace(
        "actions: [{skill: {servant: 1, slot: 1}}]",
        "actions: [{skill: {servant: 1, slot: 1}}, {skill: {servant: 1, slot: 2}}]",
    );
    let mut runner = Runner::new(config::parse(&quest)?, run, None);
    drive(
        &mut device,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    )?;
    let intents: Vec<_> = device
        .sent
        .iter()
        .map(|(intent, _)| intent.as_str())
        .collect();
    assert_eq!(
        intents,
        ["PickFirst(0)", "Start", "Skill(1, 1)", "Skill(1, 2)"]
    );
    Ok(())
}

#[test]
fn an_opening_without_its_target_marker_times_out_with_the_reason() -> Result<()> {
    let scene = scene();
    let Step::Png(frame) = png(7, &scene.live) else {
        unreachable!()
    };
    let unread = Vision::open()?.observe(
        &frame,
        &Catalog {
            templates: scene.templates.path().into(),
            mirrored: true,
            ..Default::default()
        },
    )?;
    assert!(unread.enemy_target.is_none());
    let mut steps = departure();
    steps.extend((7..=12).map(|id| {
        Step::Seen(Box::new(Observation {
            id,
            ..unread.clone()
        }))
    }));
    let mut device = device(&scene, steps)?;
    device.slow_after_start = Some(Duration::from_secs(30));
    let tmp = tempfile::tempdir()?;
    let mut journal = Journal::open(tmp.path())?;
    let run = journal.start(Path::new("q.yaml"), "digest")?;
    let quest = QUEST.replace("actions: [{", "actions: [{enemy_target: 2}, {");
    let mut runner = Runner::new(config::parse(&quest)?, run, None);
    let error = drive(
        &mut device,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    )
    .unwrap_err()
    .to_string();
    let intents: Vec<_> = device
        .sent
        .iter()
        .map(|(intent, _)| intent.as_str())
        .collect();
    assert_eq!(intents, ["PickFirst(0)", "Start"]);
    assert!(error.starts_with("[BATTLE_STAGE_UNREAD]"), "{error}");
    assert!(error.contains("そろいません"), "{error}");
    Ok(())
}
