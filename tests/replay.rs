use fgo::{config::parse, journal::Journal, runner::Runner, vision::*, *};
use std::{path::Path, time::Duration};

#[test]
fn empty_support_cli_requires_the_header_message_and_enabled_control() {
    let status = std::process::Command::new(".venv/bin/python")
        .args(["tests/data/empty_support.py", env!("CARGO_BIN_EXE_fgo")])
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn saved_card_diagnostics_distinguish_equal_counts() {
    use serde_json::{Value, json};
    use std::{fs, process::Command};

    fn mark(side: usize, seed: u64) -> Vec<u8> {
        let blocks: Vec<_> = (0..16)
            .scan(seed, |state, _| {
                *state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                Some((*state >> 56) as u8)
            })
            .collect();
        (0..side * side)
            .map(|i| blocks[4 * (4 * (i / side) / side) + 4 * (i % side) / side])
            .collect()
    }

    fn png(path: &Path, width: u32, height: u32, data: &[u8]) {
        let mut encoder = png::Encoder::new(fs::File::create(path).unwrap(), width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(data)
            .unwrap();
    }

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let templates = root.join(".local/templates");
    fs::create_dir_all(&templates).unwrap();
    let mash = Path::new(".local/upstream/mash").canonicalize().unwrap();
    fs::create_dir(root.join(".local/upstream")).unwrap();
    std::os::unix::fs::symlink(mash, root.join(".local/upstream/mash")).unwrap();
    fs::write(
        root.join(".local/catalog.json"),
        r#"{"parties":{"p":"p.png"}}"#,
    )
    .unwrap();
    fs::write(templates.join("preview.json"), r#"{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":98,"master":98,"cards":86}}"#).unwrap();
    fs::write(root.join("q.yaml"), "version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 1\nmirrored: true\nturns: [{wave: 1, actions: []}]\n").unwrap();
    png(&root.join(".local/p.png"), 16, 16, &mark(16, 13));
    png(&templates.join("preview-cards.png"), 16, 16, &mark(16, 21));
    png(&templates.join("selected-1.png"), 44, 44, &mark(44, 37));
    png(&templates.join("selected-2.png"), 44, 44, &mark(44, 59));

    let mut manifest = Vec::new();
    for (name, badges) in [
        ("first", vec![(154, 299)]),
        ("other", vec![(308, 135)]),
        ("ambiguous", vec![(154, 299), (308, 135)]),
    ] {
        let mut frame = vec![25; 868 * 440];
        for ((x, y), seed) in std::iter::once(((750, 392), 21))
            .chain(badges.into_iter().map(|position| (position, 37)))
        {
            for (row, pixels) in mark(16, seed).chunks_exact(16).enumerate() {
                let start = (y - 8 + row) * 868 + x - 8;
                frame[start..start + 16].copy_from_slice(pixels);
            }
        }
        let filename = format!("{name}.png");
        png(&root.join(&filename), 868, 440, &frame);
        manifest.push(json!({"png":filename,"points":[868,440]}));
    }
    fs::write(root.join("frames.json"), json!(manifest).to_string()).unwrap();

    let cli = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_fgo"))
            .args(args)
            .current_dir(root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let output = cli(&["replay", "q.yaml", "frames.json", "--observe-only"]);
    let frames: Vec<Value> = output
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(frames.len(), 3);
    for (frame, widgets) in frames.iter().zip([
        json!([{"face":1},null]),
        json!([{"np":1},null]),
        json!([null, null]),
    ]) {
        assert_eq!(frame["screen"], "cards");
        assert_eq!(frame["picks"], 1);
        assert_eq!(frame["selected_widgets"], widgets);
    }
    assert!(cli(&["inspect", "q.yaml", "--image", "other.png"]).contains("[Some(Np(1)), None]"));
    assert!(!root.join(".local/runs.sqlite3").exists());
}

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
        (4, "bond_up", Intent::Bond),
        (5, "win", Intent::Bond),
        (6, "exp", Intent::Exp),
        (7, "master_up", Intent::Exp),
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

#[test]
fn confirmation_precedes_departure_and_repeat() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(tmp.path());
    r.q.confirm_departure = true;
    for (id, screen) in ["support", "party", "win", "exp", "loot", "repeat"]
        .into_iter()
        .enumerate()
    {
        let mut o = Observation {
            id: id as u64 + 1,
            screen: screen.into(),
            rows: vec![Row {
                y: 0.4,
                ..Default::default()
            }],
            ..Default::default()
        };
        if screen == "party" {
            assert!(!r.needs_confirmation(&o));
            assert_eq!(j.get(&r.run.id).unwrap().departure, 0);
            o.party_ok = true;
        }
        assert_eq!(
            r.needs_confirmation(&o),
            matches!(screen, "party" | "repeat")
        );
        assert!(matches!(
            r.step(&o, Duration::ZERO, &mut j).unwrap(),
            Decision::Act(_)
        ));
    }
}

#[test]
fn mirrored_transition_is_bounded_and_never_sends() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(tmp.path());
    r.q.mirrored = true;
    let mut o = Observation {
        id: 1,
        screen: "unknown".into(),
        ..Default::default()
    };
    assert_eq!(r.step(&o, Duration::ZERO, &mut j).unwrap(), Decision::Wait);
    o.id += 1;
    assert!(matches!(
        r.step(&o, Duration::from_secs(120), &mut j).unwrap(),
        Decision::Stop(_)
    ));
    assert_eq!(j.get(&r.run.id).unwrap().departure, 0);
}

#[test]
fn scroll_back_to_cover_skipped_rows_before_refreshing() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(tmp.path());
    r.q.mirrored = true;
    for (id, pos, end, expect) in [
        (1, 96, false, Decision::Act(Intent::Scroll)),
        (2, 96, false, Decision::Wait),
        (3, 121, true, Decision::Act(Intent::ScrollBack(96))),
        (4, 121, true, Decision::Wait),
        (5, 106, true, Decision::Act(Intent::Refresh)),
    ] {
        let o = Observation {
            id,
            screen: "support".into(),
            scroll_position: Some(pos),
            end,
            refresh_ready: true,
            ..Default::default()
        };
        assert_eq!(r.step(&o, Duration::ZERO, &mut j).unwrap(), expect);
    }
}

#[test]
fn resumed_repeat_support_enters_battle_once() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(tmp.path());
    r.q.mirrored = true;
    r.q.confirm_departure = true;
    let mut o:Observation=serde_json::from_str(r#"{"screen":"support","id":1,"capture_origins":{"skills":43,"master":117,"cards":86},"rows":[{"y":0.4}]}"#).unwrap();
    assert!(r.resume_repeat_support(&o).is_err());
    r.record(&mut j, fgo::journal::Event::Depart).unwrap();
    r.record(&mut j, fgo::journal::Event::Victory).unwrap();
    r.resume_repeat_support(&o).unwrap();
    assert_eq!(
        r.step(&o, Duration::ZERO, &mut j).unwrap(),
        Decision::Act(Intent::Pick(0))
    );
    o.screen = "battle".into();
    o.wave = Some(1);
    o.turn = Some(1);
    o.id = 2;
    assert_eq!(
        r.step(&o, Duration::ZERO, &mut j).unwrap(),
        Decision::Act(Intent::Attack)
    );
    assert_eq!((r.run.departure, r.run.wins), (2, 1));
    o.id = 3;
    o.screen = "win".into();
    assert_eq!(r.step(&o, Duration::ZERO, &mut j).unwrap(), Decision::Done);
    assert!(r.run.finished);
}

#[test]
fn refresh_budget_survives_resume_until_departure() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(tmp.path());
    r.q.support.max_refreshes = 1;
    let mut o = Observation {
        id: 1,
        screen: "support".into(),
        end: true,
        refresh_ready: true,
        ..Default::default()
    };
    assert_eq!(
        r.step(&o, Duration::ZERO, &mut j).unwrap(),
        Decision::Act(Intent::Refresh)
    );
    o.id = 2;
    o.screen = "refresh_confirm".into();
    assert_eq!(
        r.step(&o, Duration::ZERO, &mut j).unwrap(),
        Decision::Act(Intent::RefreshConfirm)
    );
    let run = j.resume(&r.run.id, "q").unwrap();
    assert_eq!(run.support_refreshes, 1);
    let mut resumed = Runner::new(r.q, run, None);
    o.id = 3;
    o.screen = "support".into();
    assert_eq!(
        resumed.step(&o, Duration::ZERO, &mut j).unwrap(),
        Decision::Stop("サポート更新上限")
    );
    assert_eq!(
        j.apply(&resumed.run.id, fgo::journal::Event::Depart)
            .unwrap()
            .support_refreshes,
        0
    );
}

#[test]
fn unchanged_list_retries_only_the_last_gesture_twice() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(tmp.path());
    r.q.mirrored = true;
    for (id, pos, seconds, expect) in [
        (1, 96, 0, Decision::Act(Intent::Scroll)),
        (2, 96, 4, Decision::Wait),
        (3, 96, 5, Decision::Act(Intent::Scroll)),
        (4, 96, 7, Decision::Act(Intent::Scroll)),
        (5, 96, 9, Decision::Wait),
        (6, 121, 10, Decision::Act(Intent::ScrollBack(96))),
        (7, 121, 5, Decision::Act(Intent::ScrollBack(96))),
        (8, 106, 5, Decision::Act(Intent::Refresh)),
    ] {
        let o = Observation {
            id,
            screen: "support".into(),
            scroll_position: Some(pos),
            end: pos > 96,
            refresh_ready: true,
            ..Default::default()
        };
        assert_eq!(
            r.step(&o, Duration::from_secs(seconds), &mut j).unwrap(),
            expect
        );
    }
    assert_eq!(r.run.departure, 0);
}

#[test]
fn scrollbar_jitter_after_a_swipe_is_not_a_regression() {
    // The first bright pixel of the animated track moves by one without the
    // list moving. Only a larger step back is a different list.
    for (pos, expected) in [
        (95, Decision::Wait),
        (97, Decision::Wait),
        (94, Decision::Stop("一覧の位置が逆行しました")),
        (40, Decision::Stop("一覧の位置が逆行しました")),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let (mut runner, mut j) = setup(tmp.path());
        runner.q.mirrored = true;
        for (id, position, expect) in [(1, 96, Decision::Act(Intent::Scroll)), (2, pos, expected)] {
            let o = Observation {
                id,
                screen: "support".into(),
                scroll_position: Some(position),
                refresh_ready: true,
                ..Default::default()
            };
            assert_eq!(runner.step(&o, Duration::ZERO, &mut j).unwrap(), expect);
        }
        assert_eq!(runner.run.departure, 0);
    }
}

#[test]
fn jitter_does_not_hide_a_scroll_that_never_moved() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut runner, mut j) = setup(tmp.path());
    runner.q.mirrored = true;
    for (id, pos, seconds, expect) in [
        (1, 96, 0, Decision::Act(Intent::Scroll)),
        (2, 95, 5, Decision::Act(Intent::Scroll)),
        (3, 97, 10, Decision::Act(Intent::Scroll)),
        (4, 96, 15, Decision::Wait),
    ] {
        let o = Observation {
            id,
            screen: "support".into(),
            scroll_position: Some(pos),
            refresh_ready: true,
            ..Default::default()
        };
        assert_eq!(
            runner
                .step(&o, Duration::from_secs(seconds), &mut j)
                .unwrap(),
            expect
        );
    }
}

#[test]
fn scroll_back_stall_without_forward_progress_stops_instead_of_looping() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut runner, mut j) = setup(tmp.path());
    runner.q.mirrored = true;
    for (id, pos, expect) in [
        (1, 133, Decision::Act(Intent::Scroll)),
        (2, 161, Decision::Act(Intent::ScrollBack(133))),
        (3, 133, Decision::Act(Intent::Scroll)),
        (4, 161, Decision::Act(Intent::ScrollBack(133))),
        (5, 133, Decision::Stop("一覧の位置が進みません")),
    ] {
        let o = Observation {
            id,
            screen: "support".into(),
            scroll_position: Some(pos),
            end: false,
            refresh_ready: true,
            ..Default::default()
        };
        assert_eq!(runner.step(&o, Duration::ZERO, &mut j).unwrap(), expect);
    }
}

#[test]
fn oversized_jump_cannot_refresh_until_overlap_is_verified() {
    for (corrected, expected) in [
        (103, Decision::Act(Intent::Refresh)),
        (109, Decision::Stop("サポートの行が飛びました")),
        // Landing on or a pixel short of the start is the recovery working.
        (96, Decision::Act(Intent::Refresh)),
        (95, Decision::Act(Intent::Refresh)),
        (84, Decision::Act(Intent::Refresh)),
        (83, Decision::Stop("一覧の位置が逆行しました")),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let (mut runner, mut j) = setup(tmp.path());
        runner.q.mirrored = true;
        for (id, pos, expect) in [
            (1, 96, Decision::Act(Intent::Scroll)),
            (2, 127, Decision::Act(Intent::ScrollBack(96))),
            (3, corrected, expected),
        ] {
            let o = Observation {
                id,
                screen: "support".into(),
                scroll_position: Some(pos),
                end: id > 1,
                refresh_ready: true,
                ..Default::default()
            };
            assert_eq!(runner.step(&o, Duration::ZERO, &mut j).unwrap(), expect);
        }
        assert_eq!(runner.run.departure, 0);
    }
}

#[test]
fn preferred_selection_uses_first_fallback_only_after_the_refresh_budget() {
    let t = tempfile::tempdir().unwrap();
    let mut j = Journal::open(t.path()).unwrap();
    let run = j.start(Path::new("b"), "q").unwrap();
    let q = parse(
        "version: 1
quest: q
party: p
mirrored: true
support: {servant: Preferred, fallback: first, friends_only: true, max_refreshes: 1}
runs: 2
turns: [{wave: 1, actions: []}]",
    )
    .unwrap();
    let mut r = Runner::new(q, run, None);
    let mut o = Observation {
        screen: "support".into(),
        scroll_position: Some(200),
        end: true,
        refresh_ready: true,
        rows: vec![Row {
            y: 0.41,
            friend: Some(true),
            ..Default::default()
        }],
        ..Default::default()
    };
    for (id, screen, position, expected) in [
        (1, "support", Some(200), Decision::Act(Intent::Refresh)),
        (
            2,
            "refresh_confirm",
            None,
            Decision::Act(Intent::RefreshConfirm),
        ),
        (3, "support", Some(200), Decision::Wait),
        (4, "support", Some(200), Decision::Act(Intent::ScrollTop)),
        (5, "support", Some(200), Decision::Wait),
        (6, "support", Some(96), Decision::Act(Intent::PickFirst(0))),
    ] {
        o.id = id;
        o.screen = screen.into();
        o.scroll_position = position;
        assert_eq!(r.step(&o, Duration::ZERO, &mut j).unwrap(), expected);
    }
    assert_eq!(j.get(&r.run.id).unwrap().support_refreshes, 1);
    assert_eq!(r.run.departure, 0);
}

#[test]
fn manual_selection_and_manual_fallback_emit_no_input() {
    for selection in ["mode: manual", "fallback: manual"] {
        let t = tempfile::tempdir().unwrap();
        let mut j = Journal::open(t.path()).unwrap();
        let run = j.start(Path::new("b"), "q").unwrap();
        let q = parse(&format!(
            "version: 1
quest: q
party: p
support: {{servant: Preferred, {selection}, max_refreshes: 0}}
runs: 2
turns: [{{wave: 1, actions: []}}]"
        ))
        .unwrap();
        let mut r = Runner::new(q, run, None);
        let o = Observation {
            id: 1,
            screen: "support".into(),
            end: true,
            ..Default::default()
        };
        assert_eq!(
            r.step(&o, Duration::ZERO, &mut j).unwrap(),
            Decision::Stop("サポートを手動で選択してください")
        );
        let saved = j.get(&r.run.id).unwrap();
        assert_eq!((saved.departure, saved.support_refreshes), (0, 0));
    }
}

#[test]
fn replay_cli_plans_from_real_pngs_without_a_device() {
    let output = std::process::Command::new(".venv/bin/python")
        .args(["tests/data/offline_replay.py", env!("CARGO_BIN_EXE_fgo")])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn class_switch_never_picks_an_old_or_ambiguous_row() {
    use config::SupportClass::{Caster, Rider};
    let t = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(t.path());
    r.q.support.class_tab = Some(Caster);
    let mut frame: Observation=serde_json::from_str(r#"{"screen":"support","rows":[{"y":0.41,"fingerprint":"old"}],"geometry":{"rect":[0,0,1280,720],"window":1,"points_size":[1280,720],"pixels":[1280,720]}}"#).unwrap();
    frame.first_portrait = vec![80; 144];
    for (observed, expected) in [
        (None, Decision::Wait),
        (Some((Rider, true)), Decision::Wait),
        (
            Some((Caster, false)),
            Decision::Act(Intent::SupportTab(Caster)),
        ),
        (Some((Caster, false)), Decision::Wait),
        (None, Decision::Wait),
        (Some((Caster, true)), Decision::Wait),
    ] {
        frame.id += 1;
        frame.class_tab = observed;
        assert_eq!(
            r.step(&frame, Duration::from_secs(1), &mut j).unwrap(),
            expected
        );
        let mut new = frame.clone();
        new.id += 1;
        assert_eq!(
            mirror::guard(&frame, &new, Intent::SupportTab(Caster)).is_ok(),
            observed == Some((Caster, false))
        );
        new.class_tab = Some((Caster, true));
        assert!(mirror::guard(&frame, &new, Intent::SupportTab(Caster)).is_err());
    }
    frame.id += 1;
    frame.first_portrait[0] = 255;
    assert_eq!(
        r.step(&frame, Duration::from_secs(2), &mut j).unwrap(),
        Decision::Wait
    );
    frame.id += 1;
    frame.rows[0].fingerprint = Some("new".into());
    frame.first_portrait.fill(120);
    assert_eq!(
        r.step(&frame, Duration::from_secs(3), &mut j).unwrap(),
        Decision::Act(Intent::Pick(0))
    );
}

#[test]
fn also_all_checks_each_tab_once_per_update_and_waits_for_new_portrait() {
    use config::SupportClass::{All, Caster};
    let t = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(t.path());
    r.q.mirrored = true;
    r.q.support.class_tab = Some(Caster);
    r.q.support.also_check_all = true;
    r.q.support.swipes_per_update = Some(0);
    r.q.support.max_refreshes = 1;
    let mut frame:Observation=serde_json::from_str(r#"{"screen":"support","scroll_position":96,"rows":[{"y":0.41,"fingerprint":"r"}],"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
    frame.first_portrait = vec![70; 144];
    frame.class_tab = Some((Caster, true));
    frame.rows[0].y = 0.20;
    let mut step = |r: &mut Runner, o: &mut Observation| {
        o.id += 1;
        r.step(o, Duration::from_secs(1), &mut j).unwrap()
    };
    assert_eq!(step(&mut r, &mut frame), Decision::Wait);
    frame.all_tab = Some(true);
    assert_eq!(step(&mut r, &mut frame), Decision::Wait);
    frame.all_tab = Some(false);
    assert_eq!(
        step(&mut r, &mut frame),
        Decision::Act(Intent::SupportTab(All))
    );
    let mut check = frame.clone();
    check.id += 1;
    assert!(mirror::guard(&frame, &check, Intent::SupportTab(All)).is_ok());
    check.all_tab = Some(true);
    assert!(mirror::guard(&frame, &check, Intent::SupportTab(All)).is_err());
    frame.class_tab = Some((Caster, false));
    frame.all_tab = Some(true);
    frame.rows[0].y = 0.41;
    assert_eq!(step(&mut r, &mut frame), Decision::Wait);
    frame.first_portrait.fill(110);
    frame.rows[0].y = 0.20;
    frame.refresh_ready = true;
    assert_eq!(step(&mut r, &mut frame), Decision::Act(Intent::Refresh));
    frame.screen = "refresh_confirm".into();
    assert_eq!(
        step(&mut r, &mut frame),
        Decision::Act(Intent::RefreshConfirm)
    );
    frame.screen = "support".into();
    assert_eq!(
        step(&mut r, &mut frame),
        Decision::Act(Intent::SupportTab(Caster))
    );
    frame.first_portrait.fill(160);
    frame.class_tab = Some((Caster, true));
    frame.all_tab = Some(false);
    assert_eq!(
        step(&mut r, &mut frame),
        Decision::Act(Intent::SupportTab(All))
    );
    frame.all_tab = Some(true);
    frame.class_tab = Some((Caster, false));
    frame.first_portrait.fill(110);
    frame.rows[0].y = 0.41;
    assert_eq!(step(&mut r, &mut frame), Decision::Act(Intent::Pick(0)));
    assert_eq!(r.run.support_refreshes, 1);
}

#[test]
fn empty_repeat_support_checks_all_and_respects_the_refresh_journal() {
    use config::SupportClass::{All, Caster};
    let tmp = tempfile::tempdir().unwrap();
    let (mut r, mut j) = setup(tmp.path());
    r.q.mirrored = true;
    r.q.confirm_departure = true;
    r.q.support.class_tab = Some(Caster);
    r.q.support.also_check_all = true;
    r.q.support.max_refreshes = 1;
    let mut empty: Observation = serde_json::from_str(r#"{"screen":"support","support_empty":true,"refresh_ready":true,"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#).unwrap();
    empty.class_tab = Some((Caster, true));
    empty.all_tab = Some(false);
    r.record(&mut j, journal::Event::Depart).unwrap();
    r.record(&mut j, journal::Event::Victory).unwrap();
    r.resume_repeat_support(&empty).unwrap();
    let mut step = |r: &mut Runner, o: &mut Observation| {
        o.id += 1;
        r.step(o, Duration::ZERO, &mut j).unwrap()
    };
    assert_eq!(
        step(&mut r, &mut empty),
        Decision::Act(Intent::SupportTab(All))
    );
    let mut changed = empty.clone();
    changed.id += 1;
    assert!(mirror::guard(&empty, &changed, Intent::SupportTab(All)).is_ok());
    changed.scroll_position = Some(96);
    assert!(mirror::guard(&empty, &changed, Intent::SupportTab(All)).is_err());
    empty.class_tab = Some((Caster, false));
    empty.all_tab = Some(true);
    assert_eq!(step(&mut r, &mut empty), Decision::Act(Intent::Refresh));
    let mut confirm = Observation {
        id: empty.id,
        screen: "refresh_confirm".into(),
        ..Default::default()
    };
    assert_eq!(
        step(&mut r, &mut confirm),
        Decision::Act(Intent::RefreshConfirm)
    );
    empty.id = confirm.id;
    assert_eq!(
        step(&mut r, &mut empty),
        Decision::Act(Intent::SupportTab(Caster))
    );
    empty.class_tab = Some((Caster, true));
    empty.all_tab = Some(false);
    assert_eq!(
        step(&mut r, &mut empty),
        Decision::Act(Intent::SupportTab(All))
    );
    empty.class_tab = Some((Caster, false));
    empty.all_tab = Some(true);
    assert!(matches!(step(&mut r, &mut empty), Decision::Stop(_)));
    let run = j.get(&r.run.id).unwrap();
    assert_eq!((run.departure, run.wins, run.support_refreshes), (1, 1, 1));
    assert!(!run.repeat_support_pending);
}
