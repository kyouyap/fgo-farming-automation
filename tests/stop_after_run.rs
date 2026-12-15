use anyhow::{Result, anyhow};
use fgo::{
    config::{Fruit, parse},
    journal::{Event, Journal},
    mirror::{CheckedIntent, Geometry},
    runner::Runner,
    session::{
        Device,
        confirmation::{Kind as PromptKind, Outcome},
        drive,
        monitor_stop::{AFTER_RESULTS, BEFORE_DEPARTURE, Request},
    },
    vision::{CaptureOrigins, Observation, Row},
};
use std::{collections::VecDeque, path::Path, sync::atomic::AtomicBool, time::Duration};

const QUEST: &str = "version: 1
quest: q
party: p
runs: 2
support: {}
turns: [{wave: 1, actions: []}]
";
const MIRRORED: &str = "version: 1
quest: q
party: p
runs: unlimited
mirrored: true
ap_cost: 40
apples: [{type: bronze, limit: 3}]
support: {}
turns: [{wave: 1, actions: []}]
";

fn frame(screen: &str, mirrored: bool) -> Observation {
    Observation {
        screen: screen.into(),
        geometry: Geometry {
            window: 1,
            origin: [0, 0],
            points_size: [868, 440],
            pixels: [868, 440],
            rect: [98, 39, 697, 392],
        },
        capture_origins: mirrored.then_some(CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        }),
        party_ok: screen == "party",
        scroll_position: (screen == "support" && mirrored).then_some(96),
        rows: if screen == "support" {
            vec![Row {
                y: 0.4,
                fingerprint: Some("support-row".into()),
                ..Default::default()
            }]
        } else {
            vec![]
        },
        wave: (screen == "battle").then_some(1),
        turn: (screen == "battle").then_some(1),
        master_open: (screen == "battle").then_some(false),
        loot: (screen == "loot").then(|| [("ce".into(), 1)].into()),
        stock: if screen == "refill" {
            [(Fruit::Bronze, 20)].into()
        } else {
            Default::default()
        },
        items: if screen == "refill" {
            [(Fruit::Bronze, [0.3, 0.6])].into()
        } else {
            Default::default()
        },
        bronze_required: (screen == "refill").then_some(2),
        ..Default::default()
    }
}

struct Sequence {
    frames: VecDeque<Observation>,
    seen: u64,
    requests: VecDeque<(u64, Request)>,
    request: Option<Request>,
    sent: Vec<String>,
    fail_after_admit: bool,
    stop_at_prompt: Option<PromptKind>,
    prompts: Vec<PromptKind>,
}

impl Sequence {
    fn new(mirror: bool, screen_counts: &[(&str, usize)], requests: &[(u64, Request)]) -> Self {
        Self {
            frames: screen_counts
                .iter()
                .flat_map(|(screen, copies)| std::iter::repeat_n(frame(screen, mirror), *copies))
                .collect(),
            seen: 0,
            request: None,
            requests: requests.iter().copied().collect(),
            sent: Vec::new(),
            fail_after_admit: false,
            stop_at_prompt: None,
            prompts: vec![],
        }
    }
}

impl Device for Sequence {
    fn confirm_input(
        &mut self,
        _: &fgo::config::Quest,
        _: &fgo::journal::Run,
        kind: PromptKind,
        _: &Observation,
    ) -> Result<Outcome> {
        self.prompts.push(kind);
        if self.stop_at_prompt == Some(kind) {
            self.request = Some(Request::AfterRun);
            Ok(Outcome::StoppedAfterRun)
        } else {
            Ok(Outcome::Approved)
        }
    }

    fn observe(&mut self) -> Result<Observation> {
        let mut o = self
            .frames
            .pop_front()
            .ok_or_else(|| anyhow!("capture missing"))?;
        self.seen += 1;
        o.id = self.seen;
        if let Some((id, request)) = self.requests.front().copied()
            && id == o.id
        {
            self.request = Some(request);
            self.requests.pop_front();
        }
        Ok(o)
    }

    fn send(&mut self, input: CheckedIntent) -> Result<()> {
        self.send_guarded(input, false, |_| Ok(()))
    }

    fn send_guarded(
        &mut self,
        input: CheckedIntent,
        _stop_at_boundary: bool,
        admit: impl FnOnce(Option<Request>) -> Result<()>,
    ) -> Result<()> {
        let latest = self.observe()?;
        input.verify_latest(&latest)?;
        admit(self.stop_request()?)?;
        if self.fail_after_admit {
            return Err(anyhow!("transport stopped after reservation"));
        }
        self.sent.push(latest.screen);
        Ok(())
    }

    fn stop_request(&self) -> Result<Option<Request>> {
        Ok(self.request)
    }

    fn pause(&mut self, _: Duration) {}

    fn exhausted(&self) -> bool {
        self.frames.is_empty()
    }
}

fn setup(root: &Path, quest: &str) -> (Runner, Journal) {
    let mut j = Journal::open(root).unwrap();
    let run = j.start(Path::new("q.yaml"), "digest").unwrap();
    (Runner::new(parse(quest).unwrap(), run, None), j)
}

#[test]
fn finishes_only_the_departed_battle_and_can_resume_from_repeat() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let quest = format!("{QUEST}loot: {{templates: {{ce: [1]}}}}\n");
    let (mut runner, mut j) = setup(temp.path(), &quest);
    let mut d = Sequence::new(
        false,
        &[
            ("support", 3),
            ("party", 3),
            ("loading", 1),
            ("win", 3),
            ("exp", 3),
            ("loot", 3),
            ("repeat", 2),
        ],
        &[(7, Request::AfterRun)],
    );
    drive(&mut d, &mut runner, &mut j, &AtomicBool::new(false))?;
    assert_eq!(d.sent, ["support", "party", "win", "exp", "loot"]);
    let run = j.get(&runner.run.id)?;
    assert_eq!((run.wins, run.departure, run.last_loot), (1, 1, Some(1)));
    assert_eq!(run.loot["ce"], 1);
    assert_eq!(run.reason, AFTER_RESULTS);
    assert!(!run.active && !run.finished);
    assert!(run.usage.counts.is_empty());

    let mut resumed = Runner::new(runner.q, run, None);
    resumed.resume_results(&frame("repeat", false))?;
    let mut d = Sequence::new(false, &[("repeat", 3)], &[]);
    drive(&mut d, &mut resumed, &mut j, &AtomicBool::new(false))?;
    assert_eq!(d.sent, ["repeat"]);
    let run = j.get(&resumed.run.id)?;
    assert_eq!((run.wins, run.departure, run.last_loot), (1, 1, Some(1)));
    assert_eq!(run.loot["ce"], 1);
    Ok(())
}

#[test]
fn request_at_the_last_capture_blocks_start_repeat_and_refill() -> Result<()> {
    for (path, expected_sent, reason) in [
        (
            vec![("support", 3), ("party", 3)],
            vec!["support"],
            BEFORE_DEPARTURE,
        ),
        (vec![("repeat", 3)], vec![], AFTER_RESULTS),
        (
            vec![("repeat", 3), ("refill", 3)],
            vec!["repeat"],
            BEFORE_DEPARTURE,
        ),
    ] {
        let temp = tempfile::tempdir()?;
        let (mut runner, mut j) = setup(temp.path(), MIRRORED);
        let is_repeat = path[0].0 == "repeat";
        let request_at = path.iter().map(|(_, n)| *n as u64).sum();
        if is_repeat {
            let id = runner.run.id.clone();
            j.apply(&id, Event::Depart)?;
            runner.run = j.apply(&id, Event::Victory)?;
            runner.resume_results(&frame("repeat", true))?;
        }
        let mut d = Sequence::new(true, &path, &[(request_at, Request::AfterRun)]);
        drive(&mut d, &mut runner, &mut j, &AtomicBool::new(false))?;
        assert_eq!(d.sent, expected_sent);
        let run = j.get(&runner.run.id)?;
        let wins = u64::from(is_repeat);
        assert_eq!((run.wins, run.departure), (wins, wins));
        assert_eq!(run.reason, reason);
        assert!(!run.active && !run.finished);
        assert!(run.usage.counts.is_empty());
        assert!(run.usage.pending.is_none() && run.usage.selection.is_none());
    }
    Ok(())
}

#[test]
fn request_after_direct_support_pick_includes_the_departure_already_sent() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let (mut runner, mut j) = setup(temp.path(), MIRRORED);
    let id = runner.run.id.clone();
    j.apply(&id, Event::Depart)?;
    runner.run = j.apply(&id, Event::Victory)?;
    runner.resume_repeat_support(&frame("support", true))?;

    let mut d = Sequence::new(
        true,
        &[
            ("support", 3),
            ("loading", 1),
            ("battle", 4),
            ("win", 3),
            ("repeat", 2),
        ],
        &[(4, Request::AfterRun)],
    );
    drive(&mut d, &mut runner, &mut j, &AtomicBool::new(false))?;
    assert_eq!(d.sent, ["support", "battle", "win"]);
    let run = j.get(&id)?;
    assert_eq!((run.wins, run.departure), (2, 2));
    assert_eq!(run.reason, AFTER_RESULTS);
    assert!(!run.active && !run.finished);
    Ok(())
}

#[test]
fn immediate_stop_overrides_a_late_stop_request_before_start() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let (mut runner, mut j) = setup(temp.path(), QUEST);
    let mut d = Sequence::new(
        false,
        &[("support", 3), ("party", 3), ("win", 3)],
        &[(5, Request::AfterRun), (6, Request::Immediate)],
    );
    let error = drive(&mut d, &mut runner, &mut j, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(error.to_string(), "手動停止");
    assert_eq!(d.sent, ["support"]);
    let run = j.get(&runner.run.id)?;
    assert_eq!((run.wins, run.departure), (0, 0));
    Ok(())
}

#[test]
fn immediate_stop_still_interrupts_a_departed_battle() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let (mut runner, mut j) = setup(temp.path(), QUEST);
    let mut d = Sequence::new(
        false,
        &[("support", 3), ("party", 3), ("loading", 1), ("win", 1)],
        &[(7, Request::AfterRun), (8, Request::Immediate)],
    );
    let error = drive(&mut d, &mut runner, &mut j, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(error.to_string(), "手動停止");
    assert_eq!(d.sent, ["support", "party"]);
    let run = j.get(&runner.run.id)?;
    assert_eq!((run.wins, run.departure), (0, 1));
    assert!(run.active);
    Ok(())
}

#[test]
fn verified_repeat_is_required_for_the_deferred_results_resume() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let (mut runner, mut j) = setup(temp.path(), QUEST);
    let id = runner.run.id.clone();
    j.apply(&id, Event::Depart)?;
    runner.run = j.apply(&id, Event::Victory)?;
    let mut d = Sequence::new(
        false,
        &[("repeat", 1), ("support", 1)],
        &[(1, Request::AfterRun)],
    );
    assert!(drive(&mut d, &mut runner, &mut j, &AtomicBool::new(false)).is_err());
    assert!(d.sent.is_empty());
    assert!(j.get(&id)?.reason.is_empty());

    let mut d = Sequence::new(false, &[("repeat", 2)], &[(1, Request::AfterRun)]);
    drive(&mut d, &mut runner, &mut j, &AtomicBool::new(false))?;
    assert!(d.sent.is_empty());
    let run = j.get(&id)?;
    assert_eq!(run.reason, AFTER_RESULTS);
    assert_eq!((run.wins, run.departure), (1, 1));
    let mut resumed = Runner::new(runner.q, run, None);
    assert!(resumed.resume_results(&frame("win", false)).is_err());
    resumed.resume_results(&frame("repeat", false))?;
    Ok(())
}

#[test]
fn deferred_stop_at_repeat_approval_keeps_results_as_the_resume_point() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let confirmed = format!("{MIRRORED}confirm_departure: true\n");
    let (mut runner, mut journal) = setup(temp.path(), &confirmed);
    runner.record(&mut journal, Event::Depart)?;
    runner.record(&mut journal, Event::Victory)?;
    runner.resume_results(&frame("repeat", true))?;
    let mut mock = Sequence::new(true, &[("repeat", 3)], &[]);
    mock.stop_at_prompt = Some(PromptKind::Repeat);

    drive(
        &mut mock,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    )?;

    assert!(mock.sent.is_empty());
    let run = journal.get(&runner.run.id)?;
    assert_eq!((run.departure, run.wins), (1, 1));
    assert_eq!(run.reason, AFTER_RESULTS);
    assert!(!run.repeat_support_pending);
    Ok(())
}

#[test]
fn approved_initial_support_that_enters_battle_is_counted_once_and_sends_no_battle_input()
-> Result<()> {
    let temp = tempfile::tempdir()?;
    let confirmed = format!("{MIRRORED}confirm_departure: true\n");
    let (mut runner, mut journal) = setup(temp.path(), &confirmed);
    let mut mock = Sequence::new(true, &[("support", 4), ("battle", 2)], &[]);

    let error = drive(
        &mut mock,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    )
    .unwrap_err();

    assert!(error.to_string().contains("直接出撃"), "{error:#}");
    assert_eq!(mock.prompts, [PromptKind::Support]);
    assert_eq!(mock.sent, ["support"]);
    let run = journal.get(&runner.run.id)?;
    assert_eq!((run.departure, run.wins), (1, 0));
    assert!(run.active && !run.initial_support_pending);
    assert!(journal.resume(&run.id, "digest").is_err());
    Ok(())
}

#[test]
fn approved_initial_support_that_opens_party_only_departs_on_the_separate_start() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let confirmed =
        format!("{MIRRORED}confirm_departure: true\n").replace("runs: unlimited", "runs: 1");
    let (mut runner, mut journal) = setup(temp.path(), &confirmed);
    let mut mock = Sequence::new(true, &[("support", 4), ("party", 4), ("win", 1)], &[]);

    drive(
        &mut mock,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    )?;

    assert_eq!(mock.prompts, [PromptKind::Support, PromptKind::Start]);
    assert_eq!(mock.sent, ["support", "party"]);
    let run = journal.get(&runner.run.id)?;
    assert_eq!((run.departure, run.wins), (1, 1));
    assert!(run.finished && !run.active && !run.initial_support_pending);
    Ok(())
}

#[test]
fn interrupted_initial_support_pick_blocks_reselection_until_explicit_resolution() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let (mut runner, mut journal) = setup(temp.path(), MIRRORED);
    let mut mock = Sequence::new(true, &[("support", 3)], &[]);
    mock.fail_after_admit = true;
    assert!(
        drive(
            &mut mock,
            &mut runner,
            &mut journal,
            &AtomicBool::new(false)
        )
        .is_err()
    );
    assert!(mock.sent.is_empty());
    let id = runner.run.id;
    drop(journal);

    let mut journal = Journal::open(temp.path())?;
    let run = journal.get(&id)?;
    assert_eq!((run.departure, run.wins), (0, 0));
    assert!(!run.active && run.initial_support_pending);
    assert!(journal.resume(&id, "digest").is_err());
    let run = journal.apply(&id, Event::CancelInitialSupport)?;
    assert!(!run.initial_support_pending);
    assert!(!journal.resume(&id, "digest")?.active);
    Ok(())
}

#[test]
fn first_refill_support_resume_reserves_departure_before_any_battle_frame() -> Result<()> {
    use fgo::{recovery::RefillAp, session::safe_resume};

    for natural in [false, true] {
        let temp = tempfile::tempdir()?;
        let (runner, mut journal) = setup(temp.path(), MIRRORED);
        let id = runner.run.id;
        if natural {
            journal.apply(&id, Event::PrepareRepeat)?;
        } else {
            journal.apply(&id, Event::Select(Fruit::Bronze, None, 20))?;
            journal.apply(
                &id,
                Event::ReserveBatch(
                    Fruit::Bronze,
                    3,
                    RefillAp {
                        current: 10,
                        cap: 143,
                    },
                    40,
                ),
            )?;
            journal.apply(&id, Event::Confirmed)?;
        }
        drop(journal);
        let mut journal = Journal::open(temp.path())?;
        let support = frame("support", true);
        assert!(safe_resume(&mut journal, &id, "digest", &support).is_err());
        let mut runner = Runner::new(parse(MIRRORED)?, journal.resume(&id, "digest")?, None);
        runner.resume_repeat_support(&support)?;

        let mut mock = Sequence::new(true, &[("support", 3)], &[]);
        drive(
            &mut mock,
            &mut runner,
            &mut journal,
            &AtomicBool::new(false),
        )?;
        assert_eq!(mock.sent, ["support"]);
        let reserved = journal.get(&id)?;
        assert_eq!((reserved.departure, reserved.wins), (1, 0));
        assert!(reserved.active);
        assert!(safe_resume(&mut journal, &id, "digest", &support).is_err());
    }
    Ok(())
}

#[test]
fn stale_first_refill_support_pick_cannot_reserve_a_departure() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let (mut runner, mut journal) = setup(temp.path(), MIRRORED);
    runner.record(&mut journal, Event::PrepareRepeat)?;
    runner.resume_repeat_support(&frame("support", true))?;

    let mut mock = Sequence::new(true, &[("support", 2), ("party", 1)], &[]);
    assert!(
        drive(
            &mut mock,
            &mut runner,
            &mut journal,
            &AtomicBool::new(false)
        )
        .is_err()
    );
    assert!(mock.sent.is_empty());
    let run = journal.get(&runner.run.id)?;
    assert!(!run.active && run.departure == 0 && run.repeat_support_pending);
    Ok(())
}

#[test]
fn repeat_pick_transport_failure_keeps_the_resume_mode_after_manual_abort() -> Result<()> {
    use fgo::session::safe_resume;

    let temp = tempfile::tempdir()?;
    let (mut runner, mut journal) = setup(temp.path(), MIRRORED);
    runner.record(&mut journal, Event::PrepareRepeat)?;
    let support = frame("support", true);
    runner.resume_repeat_support(&support)?;

    let mut mock = Sequence::new(true, &[("support", 3)], &[]);
    mock.fail_after_admit = true;
    assert!(
        drive(
            &mut mock,
            &mut runner,
            &mut journal,
            &AtomicBool::new(false)
        )
        .is_err()
    );
    assert!(mock.sent.is_empty());
    let id = runner.run.id;
    drop(journal);

    let mut journal = Journal::open(temp.path())?;
    let unsettled = journal.get(&id)?;
    assert!(unsettled.active && unsettled.departure == 1);
    let aborted = journal.resolve_battle(&id, 1, false)?;
    assert!(safe_resume(&mut journal, &id, "digest", &support).is_err());
    let mut runner = Runner::new(parse(MIRRORED)?, aborted, None);
    runner.resume_repeat_support(&support)?;
    Ok(())
}
