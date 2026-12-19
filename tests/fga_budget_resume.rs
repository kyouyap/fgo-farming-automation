use fgo::{
    Decision, Intent,
    config::{Fruit::Bronze, parse},
    journal::{Event, Journal, RunProfile, extended_apples, record_revision},
    recovery::{RefillAp, next},
    vision::Observation,
};
use std::{num::NonZeroU32, path::Path};

#[test]
fn budget_extension_reopens_same_journal_and_caps_actual_refill_decisions() {
    let yaml = include_str!("../examples/lancer-vi.yaml").replace("limit: 200", "limit: 10");
    let mut quest = parse(&yaml).unwrap();
    quest.apples.truncate(1);
    assert_eq!(quest.apples[0].limit, 10);
    let folder = tempfile::tempdir().unwrap();
    let mut journal = Journal::open(folder.path()).unwrap();
    let id = journal
        .start_configured(
            Path::new("quest.yaml"),
            "digest",
            RunProfile::new(&quest, &yaml),
        )
        .unwrap()
        .id;
    journal.apply(&id, Event::Depart).unwrap();
    journal.apply(&id, Event::Victory).unwrap();
    journal
        .record_manual_refill(&id, "digest", Bronze, NonZeroU32::new(10).unwrap(), "known")
        .unwrap();
    let stopped = journal
        .apply(&id, Event::Stop("[AP_NO_BUDGET] AP不足".into()))
        .unwrap();
    let rev = record_revision(
        &rusqlite::Connection::open(folder.path().join("runs.sqlite3")).unwrap(),
        &id,
    )
    .unwrap();
    let mut screen = Observation {
        screen: "refill".into(),
        ap: Some(0),
        ap_cap: Some(142),
        bronze_required: Some(4),
        ..Default::default()
    };
    screen.stock.insert(Bronze, 100);
    screen.items.insert(Bronze, [0.5, 0.6]);
    assert!(matches!(
        next(&quest, &stopped.usage, &screen),
        Decision::Stop(_)
    ));
    let changed = journal
        .extend_apple_budget(&id, rev, "digest", Bronze, 4)
        .unwrap();
    assert_eq!(changed.usage.counts[&Bronze], 10);
    assert_eq!((changed.wins, changed.departure), (1, 1));
    assert!(
        journal
            .extend_apple_budget(&id, rev, "digest", Bronze, 4)
            .is_err()
    );
    drop(journal);

    let mut journal = Journal::open(folder.path()).unwrap();
    let resumed = journal.resume(&id, "digest").unwrap();
    quest.apples = extended_apples(&quest.apples, &resumed.apple_extensions);
    assert_eq!(quest.apples[0].limit, 14);
    assert_eq!(
        next(&quest, &resumed.usage, &screen),
        Decision::Act(Intent::Apple(Bronze))
    );
    journal
        .apply(&id, Event::Select(Bronze, None, 100))
        .unwrap();
    let selected = journal.get(&id).unwrap();
    screen.screen = "confirm".into();
    screen.selected = Some(Bronze);
    screen.confirm_at = Some([0.65, 0.8]);
    screen.quantity_max = Some(15);
    screen.quantity = Some(5);
    screen.after_ap = Some(50);
    assert!(!matches!(
        next(&quest, &selected.usage, &screen),
        Decision::Act(Intent::Confirm(_))
    ));
    screen.quantity = Some(4);
    screen.after_ap = Some(40);
    assert_eq!(
        next(&quest, &selected.usage, &screen),
        Decision::Act(Intent::Confirm(Bronze))
    );
    journal
        .apply(
            &id,
            Event::ReserveBatch(
                Bronze,
                4,
                RefillAp {
                    current: 0,
                    cap: 142,
                },
                40,
            ),
        )
        .unwrap();
    let confirmed = journal.apply(&id, Event::Reconcile(96)).unwrap();
    assert_eq!(confirmed.usage.counts[&Bronze], 14);
    assert_eq!((confirmed.wins, confirmed.departure), (1, 1));
    screen.screen = "refill".into();
    screen.stock.insert(Bronze, 96);
    assert!(matches!(
        next(&quest, &confirmed.usage, &screen),
        Decision::Stop(_)
    ));
}
