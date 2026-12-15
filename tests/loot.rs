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
