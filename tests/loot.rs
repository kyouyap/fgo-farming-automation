use fgo::{
    Decision, Intent,
    config::parse,
    journal::{Event, Journal, Run},
    runner::Runner,
    vision::{Observation, Row},
};
use std::{path::Path, time::Duration};

fn quest(runs: u32) -> String {
    format!(
        "version: 1
quest: rewards
party: p
runs: {runs}
support: {{}}
turns: [{{wave: 1, actions: []}}]
loot:
  templates: {{ce: [1], dust: [1, 2]}}
  stop_at: {{ce: 2}}"
    )
}

fn frame(id: u64, screen: &str) -> Observation {
    Observation {
        id,
        screen: screen.into(),
        party_ok: true,
        rows: vec![Row {
            y: 0.4,
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn result_pages_count_once_and_loot_is_committed_only_for_a_win() {
    let temp = tempfile::tempdir().unwrap();
    let mut journal = Journal::open(temp.path()).unwrap();
    let run = journal.start(Path::new("quest"), "digest").unwrap();
    let id = run.id.clone();
    let policy = parse(&quest(3)).unwrap();
    assert!(journal.apply(&id, Event::Loot(Default::default())).is_err());

    let mut runner = Runner::new(policy.clone(), run, None);
    for (index, (screen, action)) in [
        ("support", Intent::Pick(0)),
        ("party", Intent::Start),
        ("bond_up", Intent::Bond),
        ("bond_up", Intent::Bond),
        ("win", Intent::Bond),
        ("exp", Intent::Exp),
        ("loot", Intent::Loot),
        ("friend_request", Intent::SkipFriend),
        ("repeat", Intent::Repeat),
    ]
    .into_iter()
    .enumerate()
    {
        let mut obs = frame(index as u64 + 1, screen);
        if screen == "loot" {
            obs.loot = Some([("ce".into(), 1), ("dust".into(), 4)].into());
        }
        assert_eq!(
            runner.step(&obs, Duration::ZERO, &mut journal).unwrap(),
            Decision::Act(action)
        );
    }
    drop(journal);
    let mut journal = Journal::open(temp.path()).unwrap();
    let initial = journal.get(&id).unwrap();
    assert_eq!(
        (initial.wins, initial.departure, initial.last_loot),
        (1, 1, Some(1))
    );
    assert_eq!(
        journal
            .apply(&id, Event::Loot([("dust".into(), 4)].into()))
            .unwrap()
            .loot["dust"],
        4
    );

    journal.apply(&id, Event::Depart).unwrap();
    let pending = journal.get(&id).unwrap();
    assert!(pending.active);
    assert!(journal.resume(&id, "digest").is_err());
    assert_eq!(pending.wins, 1);
    let mut runner = Runner::new(policy, pending, None);
    let mut loot = frame(1, "loot");
    loot.loot = Some([("ce".into(), 1)].into());
    runner.recover_results(&mut journal, &loot).unwrap();
    assert_eq!(
        runner.step(&loot, Duration::ZERO, &mut journal).unwrap(),
        Decision::Done
    );
    let final_run = journal.get(&id).unwrap();
    assert_eq!(final_run.loot["ce"], 2);
    assert_eq!(final_run.loot["dust"], 4);
    assert_eq!(final_run.wins, 2);
    assert!(final_run.finished);
}

#[test]
fn final_win_waits_for_loot_and_missing_rewards_block_repeat() {
    let temp = tempfile::tempdir().unwrap();
    let mut journal = Journal::open(temp.path()).unwrap();
    let run = journal.start(Path::new("quest"), "digest").unwrap();
    let mut runner = Runner::new(parse(&quest(1)).unwrap(), run, None);
    for (index, screen) in ["support", "party", "win"].into_iter().enumerate() {
        assert!(matches!(
            runner
                .step(
                    &frame(index as u64 + 1, screen),
                    Duration::ZERO,
                    &mut journal
                )
                .unwrap(),
            Decision::Act(_)
        ));
    }
    assert_eq!(
        runner
            .step(&frame(4, "repeat"), Duration::ZERO, &mut journal)
            .unwrap(),
        Decision::Stop("戦利品未確認。報酬画面から再開してください")
    );
    assert_eq!(runner.run.wins, 1);
    assert!(!runner.run.finished);
}

#[test]
fn rejects_unregistered_or_zero_loot_limits() {
    assert!(parse(&quest(3).replace("stop_at: {ce: 2}", "stop_at: {other: 1}")).is_err());
    assert!(parse(&quest(3).replace("stop_at: {ce: 2}", "stop_at: {ce: 0}")).is_err());
    assert!(parse(&quest(3).replace("stop_at: {ce: 2}", "stop_at: {five_star_ce: 1}")).is_err());
    assert!(
        parse(&quest(3).replace(
            "stop_at: {ce: 2}",
            "stop_at_materials: {items: [other], total: 1}",
        ))
        .is_err()
    );
    let old: Run = serde_json::from_value({
        let mut data = serde_json::to_value(Run::default()).unwrap();
        data.as_object_mut().unwrap().remove("last_loot");
        data.as_object_mut().unwrap().remove("loot");
        data
    })
    .unwrap();
    assert!(old.loot.is_empty());
    assert_eq!(old.last_loot, None);
}

#[test]
fn uncertain_and_defeated_runs_remain_unresolved_after_reopen() {
    for (screen, reason) in [
        ("defeat", "敗北。出撃結果を照合してください"),
        ("unknown", "勝敗未確定。画面を照合できません"),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let mut journal = Journal::open(temp.path()).unwrap();
        let run = journal.start(Path::new("quest"), "digest").unwrap();
        let id = run.id.clone();
        let mut runner = Runner::new(parse(&quest(3)).unwrap(), run, None);
        runner
            .step(&frame(1, "support"), Duration::ZERO, &mut journal)
            .unwrap();
        runner
            .step(&frame(2, "party"), Duration::ZERO, &mut journal)
            .unwrap();
        assert_eq!(
            runner
                .step(&frame(3, screen), Duration::ZERO, &mut journal)
                .unwrap(),
            Decision::Stop(reason)
        );
        drop(journal);

        let mut journal = Journal::open(temp.path()).unwrap();
        let pending = journal.get(&id).unwrap();
        assert_eq!(pending.wins, 0);
        assert!(pending.active);
        assert!(journal.resume(&id, "digest").is_err());
    }
}

#[test]
fn material_group_stops_at_selected_verified_total_across_departures() {
    let spec = quest(3)
        .replace(
            "stop_at: {ce: 2}",
            "stop_at_materials: {items: [dust, proof], total: 3}",
        )
        .replace("dust: [1, 2]", "dust: [1, 2], proof: [1]");
    let q = parse(&spec).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut journal = Journal::open(tmp.path()).unwrap();
    let run = journal.start(Path::new("quest"), "digest").unwrap();
    let id = run.id.clone();
    journal.apply(&id, Event::Depart).unwrap();
    let run = journal.apply(&id, Event::Victory).unwrap();
    let mut runner = Runner::new(q.clone(), run, None);
    let mut first = frame(1, "loot");
    first.loot = Some([("dust".into(), 2), ("ce".into(), 1)].into());
    runner.resume_results(&first).unwrap();
    assert_eq!(
        runner.step(&first, Duration::ZERO, &mut journal).unwrap(),
        Decision::Act(Intent::Loot)
    );

    journal.apply(&id, Event::Depart).unwrap();
    let run = journal.apply(&id, Event::Victory).unwrap();
    drop(journal);
    let mut journal = Journal::open(tmp.path()).unwrap();
    let mut runner = Runner::new(q, run, None);
    let mut second = frame(1, "loot");
    second.loot = Some([("proof".into(), 1)].into());
    runner.resume_results(&second).unwrap();
    assert_eq!(
        runner.step(&second, Duration::ZERO, &mut journal).unwrap(),
        Decision::Done
    );
    let run = journal.get(&id).unwrap();
    assert_eq!((run.wins, run.departure, run.last_loot), (2, 2, Some(2)));
    assert_eq!(
        (run.loot["dust"], run.loot["proof"], run.loot["ce"]),
        (2, 1, 1)
    );
}

#[test]
fn generic_ce_limit_only_finishes_after_a_verified_drop() {
    let q = parse(&quest(3).replace(
        "stop_at: {ce: 2}",
        "five_star_ce: true\n  stop_at: {five_star_ce: 1}",
    ))
    .unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut journal = Journal::open(tmp.path()).unwrap();
    let run = journal.start(Path::new("quest"), "digest").unwrap();
    let id = run.id.clone();
    journal.apply(&id, Event::Depart).unwrap();
    let run = journal.apply(&id, Event::Victory).unwrap();
    let mut runner = Runner::new(q.clone(), run.clone(), None);
    let mut loot = frame(1, "loot");
    runner.resume_results(&loot).unwrap();
    assert!(matches!(
        runner.step(&loot, Duration::ZERO, &mut journal).unwrap(),
        Decision::Stop(_)
    ));
    let state = journal.get(&id).unwrap();
    assert!(!state.finished);
    assert!(state.loot.is_empty());
    assert_eq!(state.last_loot, None);

    let mut runner = Runner::new(q, state, None);
    runner.resume_results(&loot).unwrap();
    loot.loot = Some([("five_star_ce".into(), 1)].into());
    assert_eq!(
        runner.step(&loot, Duration::ZERO, &mut journal).unwrap(),
        Decision::Done
    );
    let state = journal.get(&id).unwrap();
    assert!(state.finished);
    assert_eq!(
        (state.wins, state.departure, state.last_loot),
        (1, 1, Some(1))
    );
    assert_eq!(state.loot["five_star_ce"], 1);
}

#[test]
fn saves_only_adjacent_pages_and_never_counts_the_overlap_twice() {
    use fgo::loot_pages::*;
    let spec = vec![
        PageSpec {
            thumb: [131, 704],
            first_y: 131,
        },
        PageSpec {
            thumb: [155, 728],
            first_y: 319,
        },
    ];
    validate(&spec).unwrap();
    let mut bad = spec.clone();
    bad[1].first_y = 132;
    assert!(validate(&bad).is_err());
    for restart in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = Journal::open(tmp.path()).unwrap();
        let id = store.start(Path::new("quest"), "hash").unwrap().id;
        store.apply(&id, Event::Depart).unwrap();
        let run = store.apply(&id, Event::Victory).unwrap();
        let mut policy = parse(&quest(3)).unwrap();
        policy.loot.as_mut().unwrap().scroll_pages = spec.clone();
        let mut runner = Runner::new(policy.clone(), run, None);
        let row = |v| fgo::loot_pages::Row {
            counts: [("dust".to_string(), v)].into(),
            samples: vec![v as u8 * 20; 252],
        };
        let mut top = frame(1, "loot");
        top.loot_page = Some(Page {
            index: 0,
            rows: [row(1), row(2)],
            drag: Some([417, 441]),
        });
        let mut last = frame(2, "loot");
        last.loot_page = Some(Page {
            index: 1,
            rows: [row(2), row(4)],
            drag: None,
        });
        runner.recover_results(&mut store, &top).unwrap();
        assert_eq!(
            runner.step(&top, Duration::ZERO, &mut store).unwrap(),
            Decision::Act(Intent::LootScroll)
        );
        assert!(store.get(&id).unwrap().loot.is_empty());
        assert!(store.apply(&id, Event::Loot(Default::default())).is_err());
        assert!(store.apply(&id, Event::Depart).is_err());
        if restart {
            top.id += 1;
            assert!(matches!(
                runner.step(&top, Duration::ZERO, &mut store).unwrap(),
                Decision::Stop(_)
            ));
            drop(store);
            store = Journal::open(tmp.path()).unwrap();
            let mut wrong = last.loot_page.clone().unwrap();
            wrong.rows[0].samples.fill(123);
            assert!(store.apply(&id, Event::LootPage(Box::new(wrong))).is_err());
            let mut wrong = last.loot_page.clone().unwrap();
            wrong.rows[0].counts.clear();
            assert!(store.apply(&id, Event::LootPage(Box::new(wrong))).is_err());
            runner = Runner::new(policy, store.resume(&id, "hash").unwrap(), None);
            runner.recover_results(&mut store, &last).unwrap();
        }
        assert_eq!(
            runner.step(&last, Duration::ZERO, &mut store).unwrap(),
            Decision::Act(Intent::Loot)
        );
        assert!(
            store
                .apply(&id, Event::LootPage(Box::new(last.loot_page.unwrap())))
                .is_err()
        );
        let done = store.get(&id).unwrap();
        assert_eq!(done.loot["dust"], 7);
        assert_eq!(done.wins, 1);
        assert!(done.loot_progress.is_none());
    }
}

#[test]
fn gui_generated_reward_limits_stop_only_for_the_enabled_threshold() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let dir = tempfile::tempdir().unwrap();
    let settings = "version: 1\nquest: rewards\nparty: p\nruns: 3\nsupport: {}\nturns: [{wave: 1, actions: []}]\n";
    for (material_cap, ce_cap, dust, proof, ce, should_stop) in [
        (Some(5), None, 2, 3, 0, true),
        (Some(5), None, 2, 2, 0, false),
        (None, Some(1), 2, 3, 1, true),
        (None, Some(1), 2, 3, 0, false),
        (None, None, 2, 3, 1, false),
    ] {
        let request = serde_json::json!({
            "base_yaml": "loot: { templates: { dust: [1, 2], proof: [1, 2, 3] }, stop_at: { proof: 1 }, save_png: true }",
            "materials": ["Dust", "Proof"],
            "material_limit": material_cap,
            "ce_limit": ce_cap,
            "save_png": false,
            "unmodified": false
        });
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fgo"))
            .current_dir(dir.path())
            .arg("fga-loot-policy")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        cmd.stdin
            .take()
            .unwrap()
            .write_all(request.to_string().as_bytes())
            .unwrap();
        let output = cmd.wait_with_output().unwrap();
        assert!(output.status.success(), "{:?}", output);
        let policy = String::from_utf8(output.stdout).unwrap();
        let q = parse(&format!("{settings}{policy}")).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let mut journal = Journal::open(tmp.path()).unwrap();
        let run = journal.start(Path::new("quest"), "digest").unwrap();
        let id = run.id.clone();
        journal.apply(&id, Event::Depart).unwrap();
        let run = journal.apply(&id, Event::Victory).unwrap();
        let mut runner = Runner::new(q, run, None);
        let mut loot = frame(1, "loot");
        loot.loot = Some([("dust".into(), dust), ("proof".into(), proof)].into());
        if ce_cap.is_some() && ce > 0 {
            loot.loot
                .as_mut()
                .unwrap()
                .insert("five_star_ce".into(), ce);
        }
        runner.resume_results(&loot).unwrap();
        assert_eq!(
            runner.step(&loot, Duration::ZERO, &mut journal).unwrap(),
            if should_stop {
                Decision::Done
            } else {
                Decision::Act(Intent::Loot)
            }
        );
        if !should_stop {
            assert_eq!(
                runner
                    .step(&frame(2, "repeat"), Duration::ZERO, &mut journal)
                    .unwrap(),
                Decision::Act(Intent::Repeat)
            );
        }
        let saved = journal.get(&id).unwrap();
        assert_eq!(saved.wins, 1);
        assert_eq!(saved.loot["proof"], u64::from(proof));
        assert_eq!(saved.finished, should_stop);
    }
}
