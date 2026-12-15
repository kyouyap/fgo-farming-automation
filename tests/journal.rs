use fgo::{config::Fruit::Gold, journal::*, recovery::RefillAp};
use std::path::Path;
#[test]
fn crash_after_confirm() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut j = Journal::open(root).unwrap();
    let r = j.start(Path::new("a"), "1").unwrap();
    j.apply(&r.id, Event::Select(Gold, Some(1), 3)).unwrap();
    j.apply(&r.id, Event::Reserve(Gold)).unwrap();
    drop(j);
    let mut j = Journal::open(root).unwrap();
    assert!(j.resume(&r.id, "1").is_err());
    let r = j.get(&r.id).unwrap();
    assert_eq!(r.usage.counts[&Gold], 1);
    assert_eq!(r.usage.pending, Some(Gold));
    assert!(j.apply(&r.id, Event::Reserve(Gold)).is_err());
    assert!(j.apply(&r.id, Event::Reconcile(8)).is_err());
    j.apply(&r.id, Event::Reconcile(2)).unwrap();
    assert_eq!(j.resume(&r.id, "1").unwrap().usage.counts[&Gold], 1);
}
#[test]
fn resume_guard() {
    let tmp = tempfile::tempdir().unwrap();
    let mut j = Journal::open(tmp.path()).unwrap();
    assert!(Journal::open(tmp.path()).is_err());
    let r = j.start(Path::new("a"), "1").unwrap();
    assert!(j.start(Path::new("b"), "2").is_err());
    assert!(j.resume("other", "1").is_err());
    assert!(j.resume(&r.id, "changed").is_err());
    j.apply(&r.id, Event::Depart).unwrap();
    assert!(j.resume(&r.id, "1").is_err());
    j.apply(&r.id, Event::Victory).unwrap();
    let r = j.apply(&r.id, Event::Victory).unwrap();
    assert_eq!(r.wins, 1);
    j.apply(&r.id, Event::Finish).unwrap();
    assert!(j.resume(&r.id, "1").is_err());
}

#[test]
fn equal_stock_cannot_refund_a_possible_send() {
    let tmp = tempfile::tempdir().unwrap();
    let mut j = Journal::open(tmp.path()).unwrap();
    let r = j.start(Path::new("q"), "d").unwrap();
    j.apply(&r.id, Event::Select(Gold, Some(10), 5)).unwrap();
    j.apply(&r.id, Event::Reserve(Gold)).unwrap();
    drop(j);
    let mut j = Journal::open(tmp.path()).unwrap();
    j.apply(&r.id, Event::Reconcile(5)).unwrap();
    let r = j.resume(&r.id, "d").unwrap();
    assert_eq!(r.usage.counts[&Gold], 1);
}

#[test]
fn batch_survives_restart() {
    use fgo::config::Fruit::Bronze;
    let tmp = tempfile::tempdir().unwrap();
    let mut j = Journal::open(tmp.path()).unwrap();
    let r = j.start(Path::new("q"), "digest").unwrap();
    j.apply(&r.id, Event::Select(Bronze, None, 666)).unwrap();
    j.apply(
        &r.id,
        Event::ReserveBatch(
            Bronze,
            3,
            RefillAp {
                current: 11,
                cap: 142,
            },
            40,
        ),
    )
    .unwrap();
    drop(j);
    let mut j = Journal::open(tmp.path()).unwrap();
    assert!(j.resume(&r.id, "digest").is_err());
    assert!(j.apply(&r.id, Event::Reconcile(665)).is_err());
    j.apply(&r.id, Event::Reconcile(663)).unwrap();
    assert_eq!(j.resume(&r.id, "digest").unwrap().usage.counts[&Bronze], 3);
}

#[test]
fn multi_run_refills_debit_once_and_reconcile_exact_stock() {
    use fgo::config::Fruit::{Bronze, Silver};
    for (fruit, n) in [(Bronze, 14), (Silver, 2)] {
        let tmp = tempfile::tempdir().unwrap();
        let mut j = Journal::open(tmp.path()).unwrap();
        let id = j.start(Path::new("test"), "digest").unwrap().id;
        j.apply(&id, Event::Select(fruit, None, 100)).unwrap();
        assert!(
            j.apply(
                &id,
                Event::ReserveBatch(
                    fruit,
                    n + 1,
                    RefillAp {
                        current: 11,
                        cap: 142
                    },
                    40
                )
            )
            .is_err()
        );
        j.apply(
            &id,
            Event::ReserveBatch(
                fruit,
                n,
                RefillAp {
                    current: 11,
                    cap: 142,
                },
                40,
            ),
        )
        .unwrap();
        assert!(
            j.apply(
                &id,
                Event::ReserveBatch(
                    fruit,
                    n,
                    RefillAp {
                        current: 11,
                        cap: 142
                    },
                    40
                )
            )
            .is_err()
        );
        assert!(j.apply(&id, Event::Reconcile(99)).is_err());
        let r = j.apply(&id, Event::Reconcile(100 - n)).unwrap();
        assert_eq!(r.usage.counts[&fruit], n);
    }
}

#[test]
fn legacy_pending_single_apple_preserves_the_existing_debit() {
    let temp = tempfile::tempdir().unwrap();
    let id = {
        let mut j = Journal::open(temp.path()).unwrap();
        let id = j.start(Path::new("q"), "digest").unwrap().id;
        j.apply(&id, Event::Select(Gold, None, 9)).unwrap();
        j.apply(&id, Event::Reserve(Gold)).unwrap();
        id
    };
    let db = rusqlite::Connection::open(temp.path().join("runs.sqlite3")).unwrap();
    db.execute(
        "UPDATE runs SET state=json_remove(state,'$.usage.pending_quantity') WHERE id=?",
        [&id],
    )
    .unwrap();
    drop(db);

    let mut j = Journal::open(temp.path()).unwrap();
    assert!(j.resume(&id, "digest").is_err());
    assert!(j.apply(&id, Event::Reconcile(7)).is_err());
    assert_eq!(
        j.apply(&id, Event::Reconcile(8)).unwrap().usage.counts[&Gold],
        1
    );
    assert!(j.apply(&id, Event::Reconcile(8)).is_err());
    assert_eq!(j.resume(&id, "digest").unwrap().usage.counts[&Gold], 1);
}

#[test]
fn manual_refill_fails_closed_when_battle_or_recovery_is_unresolved() {
    use std::num::NonZeroU32;
    let tmp = tempfile::tempdir().unwrap();
    let mut j = Journal::open(tmp.path()).unwrap();
    let id = j.start(Path::new("q"), "digest").unwrap().id;
    let used = NonZeroU32::new(2).unwrap();

    j.apply(&id, Event::Depart).unwrap();
    assert!(
        j.record_manual_refill(&id, "digest", Gold, used, "one")
            .is_err()
    );
    j.apply(&id, Event::Victory).unwrap();
    j.apply(&id, Event::Select(Gold, None, 9)).unwrap();
    assert!(
        j.record_manual_refill(&id, "digest", Gold, used, "one")
            .is_err()
    );
    j.apply(&id, Event::Reserve(Gold)).unwrap();
    assert!(
        j.record_manual_refill(&id, "digest", Gold, used, "one")
            .is_err()
    );
    assert_eq!(j.get(&id).unwrap().usage.counts[&Gold], 1);
    j.apply(&id, Event::Confirmed).unwrap();
    let recorded = j
        .record_manual_refill(&id, "digest", Gold, used, "one")
        .unwrap();
    assert_eq!(recorded.usage.counts[&Gold], 3);

    j.apply(&id, Event::Finish).unwrap();
    let other = j.start(Path::new("other"), "other").unwrap().id;
    assert!(
        j.record_manual_refill(&other, "other", Gold, used, "one")
            .is_err()
    );
    assert!(j.get(&other).unwrap().usage.counts.is_empty());
}

#[test]
fn configured_run_keeps_initial_profile_after_stop_and_restart() {
    let yaml = "version: 1
quest: 元のクエスト
party: 編成
runs: 4
support: {}
apples: [{type: gold, limit: 6}]
turns: [{wave: 1, actions: [{np: 1}]}]";
    let original = fgo::config::parse(yaml).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("quest.yaml");
    std::fs::write(&path, yaml).unwrap();
    let mut journal = Journal::open(tmp.path()).unwrap();
    let run = journal
        .start_configured(&path, "digest", RunProfile::new(&original, yaml))
        .unwrap();
    journal
        .apply(&run.id, Event::Select(Gold, None, 4))
        .unwrap();
    journal.apply(&run.id, Event::Reserve(Gold)).unwrap();
    journal.apply(&run.id, Event::Confirmed).unwrap();
    journal.apply(&run.id, Event::Stop("停止".into())).unwrap();
    drop(journal);

    let edited = yaml
        .replace("元のクエスト", "次のクエスト")
        .replace("limit: 6", "limit: 60");
    std::fs::write(&path, &edited).unwrap();
    let journal = Journal::open(tmp.path()).unwrap();
    let saved = journal.get(&run.id).unwrap();
    assert_eq!(saved.usage.counts[&Gold], 1);
    let profile = saved.profile.unwrap();
    assert!(profile.matches_yaml(yaml));
    assert!(!profile.matches_yaml(&edited));
    assert_eq!(profile.quest, "元のクエスト");
    assert_eq!(profile.target_wins, Some(4));
    assert_eq!(profile.apples[0].limit, 6);
}

#[test]
fn historical_schema_recovers_the_latest_victory_after_an_abort() -> anyhow::Result<()> {
    let temp = tempfile::tempdir()?;
    {
        let db = rusqlite::Connection::open(temp.path().join("runs.sqlite3"))?;
        db.execute_batch(
            "CREATE TABLE runs(id TEXT PRIMARY KEY,state TEXT NOT NULL,finished INTEGER NOT NULL);
             CREATE TABLE events(id TEXT, departure INTEGER, event TEXT, created TEXT DEFAULT CURRENT_TIMESTAMP);
             CREATE UNIQUE INDEX active_run ON runs(finished) WHERE finished=0;
             CREATE UNIQUE INDEX won ON events(id,departure) WHERE event='Victory';
             INSERT INTO events(id,departure,event) VALUES
                ('old',1,'Depart'),('old',1,'Abort'),('old',2,'Depart'),('old',2,'Victory');
             INSERT INTO events(id,departure,event) VALUES ('different-run',3,'Victory');",
        )?;
        let state = serde_json::json!({
            "id": "old",
            "path": "q.yaml",
            "digest": "digest",
            "wins": 1,
            "departure": 2,
            "active": false,
            "finished": false,
            "usage": {"counts": {"gold": 1}, "selection": null, "pending": null, "before_ap": null, "before_stock": null},
            "reason": "手動停止"
        });
        db.execute("INSERT INTO runs VALUES('old',?,0)", [state.to_string()])?;
    }
    let mut journal = Journal::open(temp.path())?;
    let run = journal.resume("old", "digest")?;
    assert!(run.just_won());
    assert_eq!(run.last_victory, Some(2));
    assert_eq!(run.usage.counts[&Gold], 1);
    journal.apply("old", Event::Depart)?;
    let run = journal.apply("old", Event::Abort)?;
    assert!(!run.just_won());
    assert_eq!((run.departure, run.wins), (3, 1));
    assert_eq!(run.usage.counts[&Gold], 1);
    Ok(())
}

#[test]
fn first_mirrored_debit_marks_repeat_without_changing_classic_resume() -> anyhow::Result<()> {
    use fgo::{
        config::Fruit,
        journal::{Event, Journal},
        recovery::RefillAp,
    };
    for kind in [Fruit::Blue, Fruit::Gold] {
        for mirrored in [false, true] {
            let temp = tempfile::tempdir()?;
            let mut j = Journal::open(temp.path())?;
            let id = j.start(std::path::Path::new("profile"), "digest")?.id;
            j.apply(&id, Event::Select(kind, Some(1), 3))?;
            j.apply(
                &id,
                if mirrored {
                    Event::ReserveBatch(
                        kind,
                        1,
                        RefillAp {
                            current: 1,
                            cap: 142,
                        },
                        40,
                    )
                } else {
                    Event::Reserve(kind)
                },
            )?;
            j.apply(&id, Event::Confirmed)?;
            drop(j);
            let restored = Journal::open(temp.path())?.get(&id)?;
            assert_eq!(restored.must_resume_repeat(), mirrored);
            assert_eq!(restored.usage.counts[&kind], 1);
        }
    }
    Ok(())
}

#[test]
fn only_first_victory_rearms_story_and_preserves_other_reservations() {
    use fgo::config::FlowScreen::{NetworkRetry, StoryConfirm, StorySkip};
    let tmp = tempfile::tempdir().unwrap();
    let mut journal = Journal::open(tmp.path()).unwrap();
    let id = journal.start(Path::new("a"), "q").unwrap().id;
    journal.apply(&id, Event::Depart).unwrap();
    for kind in [StorySkip, StoryConfirm, NetworkRetry] {
        journal.apply(&id, Event::ReserveFlow(kind)).unwrap();
        assert!(journal.apply(&id, Event::ReserveFlow(kind)).is_err());
    }
    journal.apply(&id, Event::Victory).unwrap();
    assert!(
        journal
            .apply(&id, Event::ReserveFlow(NetworkRetry))
            .is_err()
    );
    for kind in [StorySkip, StoryConfirm] {
        journal.apply(&id, Event::ReserveFlow(kind)).unwrap();
    }
    assert_eq!(journal.apply(&id, Event::Victory).unwrap().wins, 1);
    for kind in [StorySkip, StoryConfirm] {
        assert!(journal.apply(&id, Event::ReserveFlow(kind)).is_err());
    }
}
