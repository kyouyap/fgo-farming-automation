use fgo::{config::parse, journal::Journal, runner::Runner, vision::*, *};
use std::{path::Path, time::Duration};
fn setup(tmp: &Path) -> (Runner, Journal) {
    let mut j = Journal::open(tmp).unwrap();
    let run = j.start(Path::new("a"), "q").unwrap();
    let q = parse(
        "version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 2\nturns: [{wave: 1, actions: []}]",
    )
    .unwrap();
    (Runner::new(q, run, None), j)
}
#[test]
fn two_runs() {
    let t = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(t.path());
    let mut vision = Vision::open().unwrap();
    let data: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("data/routes.json")).unwrap();
    let mut repeats = 0;
    for round in 0..2 {
        for v in &data {
            let mut o: Observation = serde_json::from_value(v[1].clone()).unwrap();
            o.id = 1 + round * 10 + v[0].as_u64().unwrap();
            if let Some(path) = v[3].as_str() {
                let img = Frame {
                    id: o.id,
                    png: std::fs::read(format!(
                        ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/{path}"
                    ))
                    .unwrap(),
                    ..Default::default()
                };
                let actual = vision.observe(&img, &Default::default()).unwrap();
                assert_eq!(actual.screen, o.screen);
                o = actual;
            }
            let d = r.step(&o, Duration::ZERO, &mut j).unwrap();
            if d == Decision::Done {
                assert_eq!(o.screen, "win");
                assert_eq!(round, 1);
                break;
            }
            let Decision::Act(intent) = d else {
                panic!("{d:?}")
            };
            assert!(format!("{intent:?}").starts_with(v[2].as_str().unwrap()));
            if intent == Intent::Repeat {
                repeats += 1
            }
        }
    }
    assert_eq!((r.run.wins, repeats), (2, 1));
    assert!(r.run.finished);
    let o = Observation {
        screen: "refill".into(),
        ..Default::default()
    };
    assert_eq!(r.step(&o, Duration::ZERO, &mut j).unwrap(), Decision::Done);
}
#[test]
fn stop_reasons() {
    for screen in [
        "party",
        "other_quest",
        "defeat",
        "full",
        "error",
        "unknown",
        "loading",
    ] {
        let t = tempfile::tempdir().unwrap();
        let (mut r, mut j) = setup(t.path());
        let o = Observation {
            id: 1,
            screen: screen.into(),
            ..Default::default()
        };
        let delta = if screen == "loading" { 120 } else { 0 };
        assert!(matches!(
            r.step(&o, Duration::from_secs(delta), &mut j).unwrap(),
            Decision::Stop(_)
        ));
        assert!(matches!(
            r.step(&o, Duration::ZERO, &mut j).unwrap(),
            Decision::Stop(_)
        ));
    }
}

#[test]
fn bond_overlay_counts_once() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(tmp.path());
    for (id, screen, action) in [
        (1, "support", Intent::Pick(0)),
        (2, "party", Intent::Start),
        (3, "bond_up", Intent::Bond),
        (4, "win", Intent::Bond),
        (5, "exp", Intent::Exp),
        (6, "master_up", Intent::Exp),
    ] {
        let o = Observation {
            id,
            screen: screen.into(),
            rows: vec![Row {
                y: 0.4,
                ..Default::default()
            }],
            party_ok: true,
            ..Default::default()
        };
        assert_eq!(
            r.step(&o, Duration::ZERO, &mut j).unwrap(),
            Decision::Act(action)
        );
    }
    assert_eq!(r.run.wins, 1);
}
