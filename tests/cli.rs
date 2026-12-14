use fgo::{config::*, journal::*, mirror::CheckedIntent, session::*, vision::*};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
struct Fake<'a> {
    cancel: &'a AtomicBool,
    calls: u32,
    input: u32,
}
impl Device for Fake<'_> {
    fn observe(&mut self) -> anyhow::Result<Observation> {
        self.calls += 1;
        if self.calls == 2 {
            self.cancel.store(true, Ordering::SeqCst);
        }
        let mut o = Observation {
            id: self.calls as u64,
            screen: "support".into(),
            rows: vec![Row {
                y: 0.4,
                ..Default::default()
            }],
            ..Default::default()
        };
        o.geometry.window = 1;
        o.geometry.points_size = [800, 450];
        o.geometry.pixels = [1600, 900];
        o.geometry.rect = [0, 0, 1600, 900];
        Ok(o)
    }
    fn send(&mut self, _: CheckedIntent) -> anyhow::Result<()> {
        self.input += 1;
        Ok(())
    }
}
fn q() -> Quest {
    parse("version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 2\nturns: [{wave: 1, actions: []}]")
        .unwrap()
}
#[test]
fn inspect_only() {
    let mut d = Fake {
        cancel: &AtomicBool::new(false),
        calls: 0,
        input: 0,
    };
    inspect(&mut d, &q(), None).unwrap();
    assert_eq!(d.input, 0);
}
#[test]
fn cancel_between_check_and_send() {
    let c = AtomicBool::new(false);
    let mut d = Fake {
        cancel: &c,
        calls: 0,
        input: 0,
    };
    let t = tempfile::tempdir().unwrap();
    let mut j = Journal::open(t.path()).unwrap();
    let run = j.start(Path::new("q"), "h").unwrap();
    let mut r = fgo::runner::Runner::new(q(), run, None);
    assert!(drive(&mut d, &mut r, &mut j, &c).is_err());
    assert_eq!(d.input, 0);
    assert_eq!(d.calls, 2);
}
#[test]
fn resume_same_budget() {
    let tmp = tempfile::tempdir().unwrap();
    let mut j = Journal::open(tmp.path()).unwrap();
    let r = j.start(Path::new("a"), "1").unwrap();
    let id = &r.id;
    j.apply(id, Event::Select(Fruit::Gold, Some(1), 3)).unwrap();
    j.apply(id, Event::Reserve(Fruit::Gold)).unwrap();
    j.apply(id, Event::Confirmed).unwrap();
    let mut o = Observation {
        screen: "battle".into(),
        ..Default::default()
    };
    assert!(safe_resume(&mut j, id, "1", &o).is_err());
    o.screen = "support".into();
    assert_eq!(
        safe_resume(&mut j, id, "1", &o).unwrap().usage.counts[&Fruit::Gold],
        1
    );
}
#[test]
fn missing_yaml_fails_offline() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_fgo"))
        .args(["check", "no-such-quest.yaml"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("no-such-quest.yaml"));
}

fn offline_bridge(case: &str) {
    let status = std::process::Command::new(".venv/bin/python")
        .args(["tests/data/offline_mcp.py", env!("CARGO_BIN_EXE_fgo"), case])
        .status()
        .unwrap();
    assert!(status.success(), "{case}");
}
#[test]
fn changing_scale_never_sends() {
    offline_bridge("scale")
}
#[test]
fn inspect_over_stdio_is_readonly() {
    offline_bridge("readonly")
}
#[test]
fn cancel_during_recognition() {
    offline_bridge("interrupt")
}
