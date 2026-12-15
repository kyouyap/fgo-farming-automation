use anyhow::{Context, Result};
use fgo::{
    Decision, Intent,
    config::{Quest, Runs, parse},
    journal::{Event, Journal, Run},
    mirror::{CheckedIntent, Geometry, guard},
    runner::Runner,
    session::{Device, drive, monitor_stop::Request},
    vision::{CaptureOrigins, Observation, PartySelection, Row},
};
use serde_json::{Value, json};
use std::{collections::VecDeque, path::Path, sync::atomic::AtomicBool, time::Duration};

const QUEST: &str = "version: 1
quest: q
party: p
party_selection: 3
runs: 1
mirrored: true
support: {}
turns: [{wave: 1, actions: []}]
";

fn setup(root: &Path) -> Result<(Runner, Journal)> {
    let mut journal = Journal::open(root)?;
    let run = journal.start(Path::new("q.yaml"), "digest")?;
    Ok((Runner::new(parse(QUEST)?, run, None), journal))
}

fn frame(screen: &str) -> Observation {
    Observation {
        screen: screen.into(),
        geometry: Geometry {
            window: 1,
            points_size: [868, 440],
            pixels: [868, 440],
            rect: [98, 39, 697, 392],
            ..Default::default()
        },
        capture_origins: Some(CaptureOrigins {
            skills: 43,
            master: 117,
            cards: 86,
        }),
        rows: if screen == "support" {
            vec![Row {
                y: 0.4,
                ..Default::default()
            }]
        } else {
            vec![]
        },
        ..Default::default()
    }
}

fn party(current: u8, party_ok: bool) -> Observation {
    Observation {
        party_ok,
        party_selection: Some(PartySelection { current, target: 3 }),
        ..frame("party")
    }
}

struct Sequence {
    approved: Option<bool>,
    stop_after_run: bool,
    frames: VecDeque<Observation>,
    count: u64,
    sent: Vec<(Value, bool, u64)>,
    db: rusqlite::Connection,
    id: String,
}

impl Device for Sequence {
    fn stop_request(&self) -> Result<Option<Request>> {
        Ok(self.stop_after_run.then_some(Request::AfterRun))
    }

    fn accept_departure(&mut self, _: &Quest, _: u64) -> Result<()> {
        let accepted = self.approved.take().expect("unexpected approval request");
        anyhow::ensure!(accepted, "approval refused");
        Ok(())
    }
    fn observe(&mut self) -> Result<Observation> {
        let mut o = self.frames.pop_front().context("missing test capture")?;
        self.count += 1;
        o.id = self.count;
        Ok(o)
    }

    fn send(&mut self, _: CheckedIntent) -> Result<()> {
        panic!("test requires live admission and separate pre-send verification")
    }

    fn send_guarded(
        &mut self,
        input: CheckedIntent,
        _stop_at_boundary: bool,
        admit: impl FnOnce(Option<Request>) -> Result<()>,
    ) -> Result<()> {
        input.verify_latest(&self.observe()?)?;
        admit(None)?;
        let entry: String =
            self.db
                .query_row("SELECT state FROM runs WHERE id=?", [&self.id], |row| {
                    row.get(0)
                })?;
        let run: Run = serde_json::from_str(&entry)?;
        self.sent.push((
            input.arguments().clone(),
            run.party_switch_reserved,
            run.departure,
        ));
        Ok(())
    }

    fn pause(&mut self, _: Duration) {}

    fn exhausted(&self) -> bool {
        self.frames.is_empty()
    }
}

#[test]
fn changes_party_once_and_departs_only_after_full_match() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (mut runner, mut journal) = setup(tmp.path())?;
    let mut device = Sequence {
        approved: None,
        stop_after_run: false,
        frames: [
            frame("support"),
            frame("support"),
            frame("support"),
            party(1, false),
            party(1, false),
            party(1, false),
            party(1, false),
            party(3, false),
            party(3, true),
            party(3, true),
            party(3, true),
            frame("win"),
        ]
        .into(),
        count: 0,
        sent: vec![],
        db: rusqlite::Connection::open(tmp.path().join("runs.sqlite3"))?,
        id: runner.run.id.clone(),
    };
    drive(
        &mut device,
        &mut runner,
        &mut journal,
        &AtomicBool::new(false),
    )?;
    assert_eq!(
        device.sent,
        [
            (json!({"x":377, "y":196}), false, 0),
            (json!({"x":378, "y":66}), true, 0),
            (json!({"x":760, "y":389}), false, 1),
        ]
    );
    assert_eq!(runner.run.wins, 1);
    assert!(runner.run.finished);
    Ok(())
}

fn step(runner: &mut Runner, journal: &mut Journal, mut o: Observation, id: u64) -> Decision {
    o.id = id;
    runner.step(&o, Duration::ZERO, journal).unwrap()
}

#[test]
fn already_selected_party_does_not_receive_a_switch() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (mut runner, mut journal) = setup(tmp.path())?;
    assert_eq!(
        step(&mut runner, &mut journal, frame("support"), 1),
        Decision::Act(Intent::Pick(0))
    );
    assert_eq!(
        step(&mut runner, &mut journal, party(3, false), 2),
        Decision::Wait
    );
    assert_eq!(
        step(&mut runner, &mut journal, party(3, true), 3),
        Decision::Act(Intent::Start)
    );
    assert!(!runner.run.party_switch_reserved);
    Ok(())
}

#[test]
fn stale_ambiguous_and_changed_party_evidence_cannot_send() -> Result<()> {
    let original = Observation {
        id: 1,
        ..party(1, false)
    };
    let fresh = Observation {
        id: 2,
        ..original.clone()
    };
    assert!(guard(&original, &fresh, Intent::SelectParty(3)).is_ok());
    assert!(guard(&original, &fresh, Intent::SelectParty(4)).is_err());
    assert!(
        guard(
            &party(1, true),
            &Observation {
                id: 1,
                ..party(1, true)
            },
            Intent::Start
        )
        .is_err()
    );
    assert!(guard(&original, &original, Intent::SelectParty(3)).is_err());

    let mut changed = fresh.clone();
    changed.geometry.origin = [100, 40];
    assert!(guard(&original, &changed, Intent::SelectParty(3)).is_err());
    changed = fresh.clone();
    changed.screen_overlap = true;
    assert!(
        guard(
            &changed,
            &Observation {
                id: 3,
                ..changed.clone()
            },
            Intent::SelectParty(3)
        )
        .is_err()
    );
    let current = Observation {
        id: 1,
        ..party(3, true)
    };
    assert!(
        guard(
            &current,
            &Observation {
                id: 2,
                ..current.clone()
            },
            Intent::SelectParty(3)
        )
        .is_err()
    );

    for outcome in [
        frame("party"),
        party(2, false),
        Observation {
            geometry: fresh.geometry.clone(),
            screen_overlap: true,
            ..party(3, true)
        },
        Observation {
            geometry: changed_geometry(&fresh),
            ..party(3, true)
        },
    ] {
        let tmp = tempfile::tempdir()?;
        let (mut runner, mut journal) = setup(tmp.path())?;
        step(&mut runner, &mut journal, frame("support"), 1);
        assert_eq!(
            step(&mut runner, &mut journal, party(1, false), 2),
            Decision::Act(Intent::SelectParty(3))
        );
        assert!(matches!(
            step(&mut runner, &mut journal, outcome, 3),
            Decision::Stop(_)
        ));
        assert_eq!(runner.run.departure, 0);
        assert!(runner.run.party_switch_reserved);
    }
    Ok(())
}

fn changed_geometry(frame: &Observation) -> Geometry {
    Geometry {
        pixels: [440, 868],
        ..frame.geometry.clone()
    }
}

#[test]
fn restart_requires_manual_switch_if_the_reserved_attempt_has_no_effect() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (mut runner, mut journal) = setup(tmp.path())?;
    step(&mut runner, &mut journal, frame("support"), 1);
    assert_eq!(
        step(&mut runner, &mut journal, party(1, false), 2),
        Decision::Act(Intent::SelectParty(3))
    );
    let id = runner.run.id.clone();
    drop(journal);

    let mut journal = Journal::open(tmp.path())?;
    let mut resumed = Runner::new(parse(QUEST)?, journal.resume(&id, "digest")?, None);
    step(&mut resumed, &mut journal, frame("support"), 1);
    assert!(matches!(
        step(&mut resumed, &mut journal, party(1, false), 2),
        Decision::Stop(_)
    ));
    assert!(journal.apply(&id, Event::ReservePartySwitch).is_err());

    let mut resumed = Runner::new(parse(QUEST)?, journal.resume(&id, "digest")?, None);
    step(&mut resumed, &mut journal, frame("support"), 1);
    assert_eq!(
        step(&mut resumed, &mut journal, party(3, true), 2),
        Decision::Act(Intent::Start)
    );
    assert_eq!(resumed.run.departure, 1);
    Ok(())
}

#[test]
fn repeat_never_chooses_a_party() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (mut runner, mut journal) = setup(tmp.path())?;
    runner.q.runs = Runs::Unlimited;
    runner.record(&mut journal, Event::Depart)?;
    runner.record(&mut journal, Event::Victory)?;
    runner.resume_repeat_support(&frame("support"))?;
    assert_eq!(
        step(&mut runner, &mut journal, frame("support"), 1),
        Decision::Act(Intent::Pick(0))
    );
    assert!(matches!(
        step(&mut runner, &mut journal, party(1, false), 2),
        Decision::Stop(_)
    ));
    // Picking on repeat is the departure. An unexpected party view cannot undo it.
    assert_eq!(runner.run.departure, 2);
    assert!(!runner.run.party_switch_reserved);

    let mut resumed = Runner::new(runner.q, journal.get(&runner.run.id)?, None);
    assert!(resumed.resume_repeat_support(&frame("support")).is_err());
    let battle = Observation {
        ready: vec![1],
        wave: Some(1),
        turn: Some(1),
        master_open: Some(false),
        ..frame("battle")
    };
    resumed.resume_turn_one(&battle)?;
    assert_ne!(
        step(&mut resumed, &mut journal, battle, 2),
        Decision::Act(Intent::SelectParty(3))
    );
    assert_eq!(resumed.run.departure, 2);
    Ok(())
}

#[test]
fn configuration_requires_a_numbered_fixed_party_in_mirroring() {
    for bad in [
        QUEST.replace("mirrored: true", "mirrored: false"),
        QUEST.replace("party_selection: 3", "party_selection: 0"),
        QUEST.replace("party_selection: 3", "party_selection: 16"),
        QUEST.replace(
            "support: {}",
            "support: {routes: [{label: other, party: other, min_level: 1, min_np_level: 1}]}",
        ),
    ] {
        assert!(
            parse(&bad)
                .unwrap_err()
                .to_string()
                .contains("party_selection")
        );
    }
    let q: Quest = parse(QUEST).unwrap();
    assert_eq!(q.party_selection, Some(3));
}

#[test]
fn initial_manual_support_returns_to_verified_party_and_requires_approval() -> Result<()> {
    for legacy in [false, true] {
        let tmp = tempfile::tempdir()?;
        let (mut initial, mut journal) = setup(tmp.path())?;
        initial.q = parse(&QUEST.replace("support: {}", "support: {mode: manual}"))?;
        let id = initial.run.id.clone();
        assert!(
            initial
                .resume_manual_party(&mut journal, &party(3, true))
                .is_err()
        );
        if legacy {
            initial.record(
                &mut journal,
                Event::Stop(fgo::runner::MANUAL_SUPPORT.into()),
            )?;
        } else {
            assert_eq!(
                step(&mut initial, &mut journal, frame("support"), 1),
                Decision::Stop(fgo::runner::MANUAL_SUPPORT)
            );
        }
        let run = journal.get(&id)?;
        let resume = || Runner::new(initial.q.clone(), run.clone(), None);
        for incorrect in [
            party(1, true),
            party(3, false),
            frame("battle"),
            Observation {
                screen_overlap: true,
                ..party(3, true)
            },
        ] {
            assert!(
                resume()
                    .resume_manual_party(&mut journal, &incorrect)
                    .is_err()
            );
        }
        assert_eq!(journal.get(&id)?.manual_party_pending, !legacy);
        let mut repeat = resume();
        repeat.run.repeat_support_pending = true;
        assert!(
            repeat
                .resume_manual_party(&mut journal, &party(3, true))
                .is_err()
        );
        let mut changed = resume();
        changed.resume_manual_party(&mut journal, &party(3, true))?;
        let mut other = party(3, true);
        if legacy {
            other.geometry.window += 1;
        } else {
            other.capture_origins.as_mut().unwrap().cards += 1;
        }
        assert!(matches!(
            step(&mut changed, &mut journal, other, 1),
            Decision::Stop(_)
        ));

        for (approved, stop_after_run) in [(false, false), (true, true), (true, false)] {
            let mut r = Runner::new(initial.q.clone(), journal.get(&id)?, None);
            r.resume_manual_party(&mut journal, &party(3, true))?;
            assert!(r.needs_confirmation(&party(3, true)));
            let mut device = Sequence {
                approved: Some(approved),
                stop_after_run,
                frames: [
                    party(3, true),
                    party(3, true),
                    party(3, true),
                    party(3, true),
                    frame("win"),
                ]
                .into(),
                count: 0,
                sent: vec![],
                db: rusqlite::Connection::open(tmp.path().join("runs.sqlite3"))?,
                id: id.clone(),
            };
            let result = drive(&mut device, &mut r, &mut journal, &AtomicBool::new(false));
            if stop_after_run {
                result?;
                assert_eq!(device.approved, Some(true));
                assert_eq!(r.run.reason, fgo::session::monitor_stop::BEFORE_DEPARTURE);
            } else if !approved {
                let refusal = result.unwrap_err().to_string();
                assert!(refusal.contains("approval refused"));
                r.record(&mut journal, Event::Stop(refusal))?;
                assert!(device.approved.is_none());
            } else {
                result?;
                assert!(device.approved.is_none());
                assert_eq!(device.sent, [(json!({"x":760,"y":389}), false, 1)]);
                assert_eq!(r.run.wins, 1);
                assert!(!journal.get(&id)?.manual_party_pending);
                break;
            }
            let stored = journal.get(&id)?;
            assert_eq!(stored.departure, 0);
            assert!(stored.manual_party_pending);
            assert!(device.sent.is_empty());
        }
        let mut finished_attempt = Runner::new(initial.q, journal.get(&id)?, None);
        assert!(
            finished_attempt
                .resume_manual_party(&mut journal, &party(3, true))
                .is_err()
        );
    }
    Ok(())
}

#[test]
fn returning_to_support_abandons_the_saved_manual_party_handoff() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (mut runner, mut journal) = setup(tmp.path())?;
    runner.q = parse(&QUEST.replace("support: {}", "support: {mode: manual}"))?;
    assert_eq!(
        step(&mut runner, &mut journal, frame("support"), 1),
        Decision::Stop(fgo::runner::MANUAL_SUPPORT)
    );
    let id = runner.run.id.clone();
    let resumed =
        fgo::session::safe_resume(&mut journal, &id, &runner.run.digest, &frame("support"))?;
    let mut ordinary = Runner::new(runner.q, resumed, None);
    assert!(
        ordinary
            .resume_manual_party(&mut journal, &party(3, true))
            .is_err()
    );
    assert_eq!(
        step(&mut ordinary, &mut journal, frame("support"), 2),
        Decision::Stop(fgo::runner::MANUAL_SUPPORT)
    );
    let mut handoff = Runner::new(ordinary.q, journal.get(&id)?, None);
    handoff.resume_manual_party(&mut journal, &party(3, true))
}

const ROUTE_PARTIES: &str = "version: 1
quest: route-example
mirrored: true
party: default
runs: 3
confirm_departure: true
support:
  routes:
    - {label: alpha, servant: A, party: one, party_selection: 1, actions: [{np: 1}], min_np_level: 1, min_level: 1}
    - {label: beta, servant: B, party: three, party_selection: 3, actions: [{np: 2}], min_np_level: 1, min_level: 1}
turns: [{wave: 1, actions: [{np: 1}]}]
";

fn routed(rows: &[&str]) -> Observation {
    let mut o = frame("support");
    o.rows = rows
        .iter()
        .enumerate()
        .map(|(i, name)| Row {
            name: Some((*name).into()),
            np: Some("abc".into()),
            y: 0.4 + i as f64 * 0.2,
            level: Some(101),
            np_level: Some(2),
            ..Default::default()
        })
        .collect();
    o
}

#[test]
fn routed_party_change_keeps_the_verified_slot_across_repeat_resume() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut j = Journal::open(tmp.path())?;
    let q = parse(ROUTE_PARTIES)?;
    assert_eq!(q.battle_variant(1).unwrap().party_selection, Some(3));
    let run = j.start(Path::new("route.yaml"), "digest")?;
    let mut r = Runner::new(q.clone(), run, None);
    assert_eq!(
        step(&mut r, &mut j, routed(&["B"]), 1),
        Decision::Act(Intent::Pick(0))
    );
    assert_eq!(r.run.verified_party_slot, None);
    assert_eq!(
        step(&mut r, &mut j, party(1, false), 2),
        Decision::Act(Intent::SelectParty(3))
    );
    assert_eq!(
        step(&mut r, &mut j, party(3, true), 3),
        Decision::Act(Intent::Start)
    );
    assert_eq!(r.run.verified_party_slot, Some(3));
    r.record(&mut j, Event::Victory)?;
    let both = routed(&["A", "B"]);
    let mut stale = r.run.clone();
    stale.verified_party_slot = None;
    let mut r = Runner::new(q.clone(), j.get(&r.run.id)?, None);
    r.resume_repeat_support(&both)?;
    assert_eq!(
        step(&mut r, &mut j, both.clone(), 4),
        Decision::Act(Intent::Pick(1))
    );
    assert_eq!(r.q.party, "three");
    assert_eq!(r.run.departure, 2);
    let mut missing = Runner::new(q, stale, None);
    assert!(missing.resume_repeat_support(&both).is_err());
    Ok(())
}

#[test]
fn route_slot_requires_a_complete_consistent_mapping() {
    for bad in [
        ROUTE_PARTIES.replace("party_selection: 3,", ""),
        ROUTE_PARTIES.replace("party_selection: 3", "party_selection: 16"),
        ROUTE_PARTIES.replace("party: three", "party: one"),
        ROUTE_PARTIES.replace("party_selection: 3", "party_selection: 1"),
        ROUTE_PARTIES.replace(
            "party_selection: 3",
            "party_selection: 1, repeat_only: true",
        ),
        ROUTE_PARTIES.replace("party: three", "party: three, repeat_only: true"),
        ROUTE_PARTIES.replace("party: default", "party: default\nparty_selection: 1"),
    ] {
        assert!(parse(&bad).is_err(), "{bad}");
    }
}
