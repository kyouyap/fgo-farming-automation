use fgo::{config::Fruit::Gold, journal::*};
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
