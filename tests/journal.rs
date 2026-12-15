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
