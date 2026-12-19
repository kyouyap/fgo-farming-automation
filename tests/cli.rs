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
        .args([
            "tests/data/offline_mcp.py",
            env!("CARGO_BIN_EXE_fgo"),
            case,
            env!("CARGO_BIN_EXE_farm-status"),
        ])
        .status()
        .unwrap();
    assert!(status.success(), "{case}");
}
#[test]
fn monitor_confirms_each_departure_and_rejects_stale_or_cancelled_prompts() {
    for case in [
        "gui-approve",
        "gui-pause",
        "gui-permission",
        "gui-reject",
        "gui-stop",
        "gui-display",
        "gui-geometry",
    ] {
        offline_bridge(case);
    }
}

#[test]
fn changing_scale_never_sends() {
    offline_bridge("scale")
}
#[test]
fn mission_control_requires_a_fresh_capture_without_resending() {
    offline_bridge("recovered");
}
#[test]
fn unavailable_window_probe_never_reuses_an_uncertain_target_or_resends() {
    for case in [
        "window-id-transient",
        "window-id-persistent",
        "window-id-replaced",
        "window-id-moved",
        "window-id-startup",
    ] {
        offline_bridge(case);
    }
}

#[test]
fn changed_dialog_at_final_status_blocks_a_prepared_tap() {
    offline_bridge("changed-dialog");
}
#[test]
fn moving_the_window_blocks_a_prepared_tap() {
    offline_bridge("moved");
}
#[test]
fn disconnect_at_the_final_status_blocks_a_prepared_tap() {
    offline_bridge("disconnected");
}
#[test]
fn lost_tap_reply_is_never_resent() {
    offline_bridge("lost");
}
// #46: the stop names a hidden, missing or ambiguous mirroring window. The
// probe is re-read exactly like a missing window, and nothing is resent.
#[test]
fn window_probe_reasons_never_change_the_recheck() {
    for case in [
        "window-id-hidden",
        "window-id-nowindow",
        "window-id-ambiguous",
        "window-id-hidden-transient",
    ] {
        offline_bridge(case);
    }
}
// Uncalibrated taps (Pick, Start) are identical on both transports.
#[test]
fn fast_transport_matches_standard_on_uncalibrated_taps() {
    for case in [
        "scale",
        "moved",
        "changed-dialog",
        "recovered",
        "disconnected",
    ] {
        offline_bridge(&format!("parity-{case}"));
    }
}
#[test]
fn fast_transport_never_resends_a_lost_tap() {
    offline_bridge("parity-lost");
}
// A calibrated scrollbar tap is the input the fast transport changes. It must
// carry "fgo_skip_report" when sent and stop at the same final checks.
#[test]
fn fast_routine_taps_keep_the_final_check_on_a_calibrated_mirror() {
    for case in [
        "mirrored-sent",
        "mirrored-moved",
        "mirrored-disconnected",
        "mirrored-changed",
    ] {
        offline_bridge(&format!("parity-{case}"));
    }
}
#[test]
fn inspect_over_stdio_is_readonly() {
    offline_bridge("readonly")
}
#[test]
fn cancel_during_capture() {
    offline_bridge("interrupt")
}

#[test]
fn inspect_empty_turns_without_party_never_enables_run() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let yaml = root.join("inspect.yaml");
    std::fs::write(&yaml, "version: 1\nquest: support\nparty: pending\nruns: 1\nsupport: {grand: true, min_grand_score: 16, require_bond_np50: true}\nturns: []").unwrap();
    std::fs::write(root.join("catalog.json"), r#"{"parties":{}}"#).unwrap();
    let image = ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/support/jp_score_grand_14_16_62_16.png";
    assert_eq!(
        execute(
            Command::Inspect {
                yaml: yaml.clone(),
                image: Some(image.into())
            },
            root
        )
        .unwrap(),
        std::process::ExitCode::SUCCESS
    );
    // The normal parser rejects this file before any input-capable flow.
    assert!(parse(&std::fs::read_to_string(&yaml).unwrap()).is_err());
}

#[test]
fn changed_support_before_input_rechecks_list_without_sending_stale_pick() {
    struct List {
        frame: u64,
        taps: Vec<u64>,
    }
    impl Device for List {
        fn observe(&mut self) -> anyhow::Result<Observation> {
            self.frame += 1;
            anyhow::ensure!(self.frame <= 4, "end of frames");
            let mut o: Observation = serde_json::from_str(
                r#"{"screen":"support","scroll_position":125,"last_level":100,"end":true,"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
            )?;
            o.id = self.frame;
            o.rows.push(Row {
                y: if self.frame == 1 { 0.4 } else { 0.7 },
                ..Default::default()
            });
            Ok(o)
        }
        fn send(&mut self, input: CheckedIntent) -> anyhow::Result<()> {
            self.taps.push(input.arguments()["y"].as_u64().unwrap());
            anyhow::bail!("end of input")
        }
    }
    let t = tempfile::tempdir().unwrap();
    let mut j = Journal::open(t.path()).unwrap();
    let run = j.start(Path::new("q"), "h").unwrap();
    let mut quest = q();
    quest.mirrored = true;
    let mut r = fgo::runner::Runner::new(quest, run, None);
    let mut d = List {
        frame: 0,
        taps: vec![],
    };
    assert!(drive(&mut d, &mut r, &mut j, &AtomicBool::new(false)).is_err());
    assert_eq!(d.taps, vec![313]);
}

#[test]
fn one_skill_only_accelerates_once_even_with_repeated_animation_frames() {
    struct Replay {
        changed_canvas: bool,
        step: usize,
        taps: Vec<serde_json::Value>,
    }
    impl Device for Replay {
        fn observe(&mut self) -> anyhow::Result<Observation> {
            let screens = [
                "battle",
                "battle",
                "battle",
                "unknown",
                "skill_animation",
                "skill_animation",
                "skill_animation",
                "defeat",
            ];
            let screen = screens
                .get(self.step)
                .ok_or_else(|| anyhow::anyhow!("end"))?;
            self.step += 1;
            let mut o: Observation = serde_json::from_str(
                r#"{
                "wave":1,"turn":1,"master_open":false,"ready":[1],
                "capture_origins":{"skills":43,"master":117,"cards":86}
            }"#,
            )?;
            o.id = self.step as u64;
            o.screen = screen.to_string();
            if self.step == 4 && self.changed_canvas {
                o.mirror_canvas = Some([0, 0, 868, 440]);
            }
            o.geometry.window = 1;
            o.geometry.points_size = [868, 440];
            o.geometry.pixels = [868, 440];
            o.geometry.rect = [98, 39, 697, 392];
            Ok(o)
        }
        fn send(&mut self, input: CheckedIntent) -> anyhow::Result<()> {
            self.taps.push(input.arguments().clone());
            Ok(())
        }
    }
    for changed_canvas in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let mut journal = Journal::open(tmp.path()).unwrap();
        let run = journal.start(Path::new("q"), "h").unwrap();
        let mut quest = q();
        quest.mirrored = true;
        quest.confirm_departure = true;
        quest.turns[0].actions.push(Action::Skill {
            skill: Skill {
                servant: 1,
                slot: 1,
                target: None,
            },
        });
        let mut runner = fgo::runner::Runner::new(quest, run, None);
        runner.record(&mut journal, Event::Depart).unwrap();
        let mut device = Replay {
            changed_canvas,
            step: 0,
            taps: vec![],
        };
        runner.resume_turn_one(&device.observe().unwrap()).unwrap();
        device.step = 0;
        assert!(
            drive(
                &mut device,
                &mut runner,
                &mut journal,
                &AtomicBool::new(false)
            )
            .is_err()
        );
        assert_eq!(device.step, 8);
        assert_eq!(device.taps[0], serde_json::json!({"x":83,"y":343}));
        if !changed_canvas && std::env::var_os("FGO_NO_SKILL_SKIP").is_none() {
            assert_eq!(device.taps[1], serde_json::json!({"x":237,"y":259}));
            assert_eq!(device.taps.len(), 2);
        } else {
            assert_eq!(device.taps.len(), 1);
        }
    }
}

#[test]
fn bond_fade_and_consecutive_overlays_do_not_duplicate_victory() {
    struct Results {
        frames: std::vec::IntoIter<&'static str>,
        id: u64,
        taps: Vec<u64>,
    }
    impl Device for Results {
        fn observe(&mut self) -> anyhow::Result<Observation> {
            let name = self.frames.next().ok_or_else(|| anyhow::anyhow!("end"))?;
            self.id += 1;
            let mut o: Observation = serde_json::from_str(
                r#"{"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"window":1,"points_size":[868,440],"pixels":[868,440],"rect":[98,39,697,392]}}"#,
            )?;
            o.id = self.id;
            o.screen = name.into();
            o.exp_prompt = name == "exp";
            Ok(o)
        }
        fn send(&mut self, _: CheckedIntent) -> anyhow::Result<()> {
            self.taps.push(self.id);
            Ok(())
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let mut j = Journal::open(tmp.path()).unwrap();
    let run = j.start(Path::new("q"), "h").unwrap();
    let mut quest = q();
    quest.mirrored = true;
    quest.confirm_departure = true;
    let mut r = fgo::runner::Runner::new(quest, run, None);
    r.record(&mut j, Event::Depart).unwrap();
    let mut d = Results {
        frames: vec![
            "win", "win", "unknown", "win", "bond_up", "bond_up", "bond_up", "bond_up", "bond_up",
            "win", "win", "exp", "exp",
        ]
        .into_iter(),
        id: 0,
        taps: vec![],
    };
    r.recover_results(&mut j, &d.observe().unwrap()).unwrap();
    let err = drive(&mut d, &mut r, &mut j, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(err.to_string(), "end");
    assert_eq!(d.taps, vec![7, 9, 11, 13]);
    assert_eq!(j.get(&r.run.id).unwrap().wins, 1);
}

#[test]
fn yaml_only_needs_neither_assets_nor_a_device_and_writes_no_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.yaml");
    let check = || {
        std::process::Command::new(env!("CARGO_BIN_EXE_fgo"))
            .current_dir(dir.path())
            .args(["check", "--yaml-only", "sample.yaml"])
            .output()
            .unwrap()
    };
    std::fs::write(&path, include_str!("../examples/lancer-vi.yaml")).unwrap();
    assert!(check().status.success());
    std::fs::write(&path, "quest: broken").unwrap();
    assert!(!check().status.success());
    assert!(!dir.path().join(".local").exists());
}

#[test]
fn reconcile_ap_records_verified_manual_use_once_without_a_device() {
    use sha2::{Digest, Sha256};
    use std::{fs, process::Command as ProcessCommand};

    let workspace = tempfile::tempdir().unwrap();
    let root = workspace.path().join(".local");
    fs::create_dir(&root).unwrap();
    let profile = workspace.path().join("quest.yaml");
    let yaml = "version: 1\nquest: q\nparty: p\nsupport: {}\nruns: 2\napples: [{type: bronze, limit: 3}]\nturns: [{wave: 1, actions: []}]\n";
    fs::write(&profile, yaml).unwrap();
    fs::write(
        root.join("catalog.json"),
        serde_json::json!({"parties":{"p":root.join("party.png")}}).to_string(),
    )
    .unwrap();
    fs::write(root.join("party.png"), b"locally registered fixture").unwrap();
    let quest = parse(yaml).unwrap();
    let catalog = fgo::catalog::resolve(&quest, &root).unwrap();
    let mut hash = Sha256::new();
    hash.update(yaml);
    hash.update(&catalog.digest);
    let digest = format!("{:x}", hash.finalize());
    let id = {
        let mut journal = Journal::open(&root).unwrap();
        journal.start(&profile, &digest).unwrap().id
    };
    let record = |id: &str, fruit: &str, used: &str, receipt: &str| {
        ProcessCommand::new(env!("CARGO_BIN_EXE_fgo"))
            .current_dir(workspace.path())
            .args([
                "reconcile-ap",
                id,
                "--fruit",
                fruit,
                "--used",
                used,
                "--receipt",
                receipt,
            ])
            .output()
            .unwrap()
    };

    let first = record(&id, "bronze", "2", "run-1");
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(String::from_utf8_lossy(&first.stdout).contains("りんごの残り予算 [(Bronze, 1)]"));
    assert!(record(&id, "bronze", "2", "run-1").status.success());
    assert!(!record(&id, "bronze", "1", "run-1").status.success());
    assert!(!record(&id, "silver", "1", "run-2").status.success());
    assert!(
        !record("another-run", "bronze", "1", "run-2")
            .status
            .success()
    );
    assert!(!record(&id, "bronze", "0", "run-2").status.success());

    let over = record(&id, "bronze", "2", "run-2");
    assert!(over.status.success());
    assert!(String::from_utf8_lossy(&over.stdout).contains("りんごの残り予算 [(Bronze, 0)]"));
    fs::write(&profile, yaml.replace("limit: 3", "limit: 30")).unwrap();
    assert!(!record(&id, "bronze", "9", "run-3").status.success());
    assert_eq!(
        Journal::open(&root).unwrap().get(&id).unwrap().usage.counts[&Fruit::Bronze],
        4
    );
    let db = rusqlite::Connection::open(root.join("runs.sqlite3")).unwrap();
    let events: u32 = db
        .query_row(
            "SELECT count(*) FROM events WHERE id=? AND event='ManualRefill'",
            [&id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(events, 2);
}

#[test]
fn full_check_verifies_pins_and_png_without_python_or_device() {
    offline_bridge("check");
}

#[test]
fn skill_delay_applies_without_skip_and_checks_cancellation_while_waiting() {
    use std::time::Duration;
    struct Sim<'a> {
        id: u64,
        elapsed: Duration,
        sent: usize,
        interrupt: Option<&'a AtomicBool>,
    }
    impl Device for Sim<'_> {
        fn observe(&mut self) -> anyhow::Result<Observation> {
            self.id += 1;
            let mut o: Observation = serde_json::from_str(
                r#"{"screen":"battle","wave":1,"turn":1,"ready":[1],"master_open":false,"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
            )?;
            o.id = self.id;
            Ok(o)
        }
        fn send(&mut self, _: CheckedIntent) -> anyhow::Result<()> {
            self.sent += 1;
            Ok(())
        }
        fn exhausted(&self) -> bool {
            self.sent > 0
        }
        fn pause(&mut self, dt: Duration) {
            self.elapsed += dt;
            if let Some(cancel) = self.interrupt {
                cancel.store(true, Ordering::SeqCst);
            }
        }
    }
    let input = "version: 1\nquest: q\nparty: p\nsupport: {}\nmirrored: true\nruns: 1\nconfirm_departure: true\ntiming: {skip_skill: false, skill_ms: 405, wait_percent: 125}\nturns: [{wave: 1, actions: [{skill: {servant: 1, slot: 1}}]}]";
    for (a, b) in [
        ("405", "5001"),
        ("125", "24"),
        ("125", "301"),
        ("skill_ms", "unknown_ms"),
    ] {
        assert!(parse(&input.replace(a, b)).is_err());
    }
    // Interrupting the turn delay must send nothing. Disable that delay
    // separately to exercise interruption during the post-skill pause.
    for (before_turn, gesture, interrupt, sent, elapsed) in [
        (0, 0, true, 1, 100),
        (0, 0, false, 1, 507),
        (450, 0, true, 0, 100),
        (450, 0, false, 1, 563 + 507),
        (0, 300, false, 1, 375 + 507),
        (0, 5000, true, 1, 100),
    ] {
        let yaml = input.replace(
            "skip_skill:",
            &format!("before_turn_ms: {before_turn}, gestures: {{tap_ms: {gesture}, swipe_ms: 700}}, skip_skill:"),
        );
        let t = tempfile::tempdir().unwrap();
        let mut j = Journal::open(t.path()).unwrap();
        let run = j.start(Path::new("q"), "h").unwrap();
        let mut r = fgo::runner::Runner::new(parse(&yaml).unwrap(), run, None);
        r.record(&mut j, Event::Depart).unwrap();
        let cancel = AtomicBool::new(false);
        let mut d = Sim {
            id: 0,
            elapsed: Duration::ZERO,
            sent: 0,
            interrupt: interrupt.then_some(&cancel),
        };
        r.resume_turn_one(&d.observe().unwrap()).unwrap();
        let res = drive(&mut d, &mut r, &mut j, &cancel);
        assert_eq!(res.is_err(), interrupt, "{res:?}");
        assert_eq!(d.sent, sent);
        assert_eq!(d.elapsed.as_millis(), elapsed);
    }
}

#[test]
fn support_scroll_wait_depends_on_the_verified_gesture() {
    use std::time::Duration;
    #[derive(Default)]
    struct List {
        id: u64,
        elapsed: Duration,
        sent: bool,
        calibrated: bool,
    }
    impl Device for List {
        fn observe(&mut self) -> anyhow::Result<Observation> {
            self.id += 1;
            anyhow::ensure!(self.id < 8);
            let mut o: Observation = serde_json::from_str(
                r#"{"screen":"support","scroll_position":96,"end":false,"capture_origins":{"skills":43,"master":117,"cards":86},"geometry":{"rect":[98,39,697,392],"window":1,"points_size":[868,440],"pixels":[868,440]}}"#,
            )?;
            o.id = self.id;
            if !self.calibrated {
                o.capture_origins = None;
            }
            Ok(o)
        }
        fn send(&mut self, checked: CheckedIntent) -> anyhow::Result<()> {
            assert_eq!(
                checked.method(),
                if self.calibrated { "tap" } else { "swipe" }
            );
            self.sent = true;
            Ok(())
        }
        fn exhausted(&self) -> bool {
            self.sent
        }
        fn pause(&mut self, delay: Duration) {
            self.elapsed += delay;
        }
    }
    let yaml = "version: 1\nquest: q\nparty: p\nmirrored: true\nsupport: {}\nruns: 1\ntiming: {scroll_ms: 24, gestures: {tap_ms: 300, swipe_ms: 700}}\nturns: [{wave: 1, actions: []}]";
    for invalid in [
        "swipe_ms: 5001",
        "swipe_ms: -1",
        "swipe: 250",
        "tap_ms: 300",
    ] {
        assert!(parse(&yaml.replace("swipe_ms: 700", invalid)).is_err());
    }
    for (calibrated, expected) in [(true, 324), (false, 724)] {
        let t = tempfile::tempdir().unwrap();
        let mut j = Journal::open(t.path()).unwrap();
        let run = j.start(Path::new("q"), "h").unwrap();
        let mut r = fgo::runner::Runner::new(parse(yaml).unwrap(), run, None);
        let mut d = List {
            calibrated,
            ..Default::default()
        };
        drive(&mut d, &mut r, &mut j, &AtomicBool::new(false)).unwrap();
        assert_eq!(d.elapsed, Duration::from_millis(expected));
    }
}

#[test]
fn live_support_crops_are_read_only_and_reject_changes() {
    offline_bridge("crops");
    offline_bridge("crops-iphone");
}

#[test]
fn refill_only_is_an_explicit_repeat_refill_cli_option() {
    let tool = env!("CARGO_BIN_EXE_fgo");
    let help = std::process::Command::new(tool).args(["run", "--help"]).output().unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--stop-after-refill"));
    let missing_context = std::process::Command::new(tool)
        .args(["run", "untouched.yaml", "--stop-after-refill"])
        .output().unwrap();
    assert!(!missing_context.status.success());
    assert!(String::from_utf8_lossy(&missing_context.stderr).contains("--repeat-refill"));
}
