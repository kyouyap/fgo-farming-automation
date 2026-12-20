use fgo::native_vision::panel::Profile;
use std::{fs, path::Path};

const ROOT: &str = ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots";

#[test]
fn ce_confirmation_needs_material_and_target_evidence() {
    let root = Path::new(ROOT);
    let p: Profile = serde_yaml_ng::from_str(
        r#"
size: [1920,1080]
panels:
  - screen: enhance
    title: {image: enhancement/craft_essence/confirm.png, rect: [808,160,310,76]}
    button: {image: enhancement/craft_essence/confirm.png, rect: [1100,844,310,71]}
    fields:
      cost: !digits [1043,557,160,59]
      qp: !digits [940,617,260,53]
"#,
    )
    .unwrap();
    let data = fs::read(root.join("enhancement/craft_essence/confirm.png")).unwrap();
    let panel = p.reader(root).read(&data).unwrap();
    assert_eq!(panel.fields["cost"], 12720);
    assert_eq!(panel.fields["qp"], 1479388408);
    assert!(panel.checked().is_err());
}

fn sample_png(path: &Path, seed: u32) {
    let mut noise = seed;
    let pixels: Vec<u8> = (0..320 * 180)
        .map(|_| {
            noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
            (noise >> 24) as u8
        })
        .collect();
    let mut enc = png::Encoder::new(fs::File::create(path).unwrap(), 320, 180);
    enc.set_color(png::ColorType::Grayscale);
    enc.write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
}

#[test]
fn gift_receipt_uses_verified_images_and_survives_an_interrupted_cli() {
    use std::process::Command;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for (file, seed) in [("before", 1), ("success", 2), ("change", 3)] {
        sample_png(&root.join(file), seed);
    }
    let yaml = concat!(
        include_str!("data/gift-panel.yaml"),
        r#"observations:
  - receipt: first
    before: before
    recheck: before
    result: success
"#
    );
    let run = |contents: &str| {
        fs::write(root.join("action.yaml"), contents).unwrap();
        Command::new(env!("CARGO_BIN_EXE_review-actions"))
            .current_dir(root)
            .args(["action.yaml", "--frames", "--journal", "actions.sqlite3"])
            .env("PATH", "/nonexistent")
            .output()
            .unwrap()
    };
    for bad in [
        yaml.replace("recheck: before", "recheck: change"),
        yaml.replace("recheck: before", "recheck: success"),
        yaml.replace("value: ember", "value: other"),
        yaml.replace("value: 7", "value: 4"),
    ] {
        assert!(!run(&bad).status.success());
    }
    let partial = run(&yaml.replace("result: success", "result: change"));
    assert!(
        String::from_utf8_lossy(&partial.stderr).contains("結果未確認"),
        "{partial:?}"
    );
    assert!(
        !run(&yaml.replace("receipt: first", "receipt: next"))
            .status
            .success()
    );
    for _ in 0..2 {
        let output = run(yaml);
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("抽選・受取数 5"));
    }
    assert!(
        !run(&yaml.replace("receipt: first", "receipt: next"))
            .status
            .success()
    );
    let alias = run(&yaml.replace("receipt: first", "receipt: alias"));
    assert!(
        String::from_utf8_lossy(&alias.stderr).contains("結果画像"),
        "{alias:?}"
    );
    let again = run(yaml);
    assert!(
        again.status.success() && String::from_utf8_lossy(&again.stdout).contains("抽選・受取数 5")
    );
    assert!(!root.join(".local").exists());
}

#[test]
fn panel_actions_verify_conditions_results_and_recovery_with_mock_mcp() {
    mock_panel_actions(None);
}

#[test]
fn ember_selection_requires_fresh_spend_approval_and_verified_low_qp_fallback() {
    mock_panel_actions(Some("embers"));
}

#[test]
fn enhancement_outcomes_keep_gross_debits_and_resume_actual_progress() {
    mock_panel_actions(Some("enhancement-outcomes"));
}

#[test]
fn ascension_returns_once_to_the_verified_level_screen_before_the_batch_continues() {
    mock_panel_actions(Some("ascension-return"));
}

#[test]
fn ce_bomb_allowlist_repeats_only_from_a_verified_base_list() {
    mock_panel_actions(Some("ce-repeat"));
}

#[test]
fn ce_material_pages_replay_a_verified_return_to_the_same_pixels() {
    mock_panel_actions(Some("ce-pages"));
}

#[test]
fn gift_embers_mixed_lists_stop_before_unapproved_or_out_of_range_rows() {
    mock_panel_actions(Some("gift-embers"));
}

#[test]
fn skill_locks_require_positive_registration_and_survive_interrupted_selection() {
    mock_panel_actions(Some("locked-skills"));
}

fn mock_panel_actions(only: Option<&str>) {
    let temp = tempfile::tempdir().unwrap();
    for (file, seed) in [("before", 1), ("success", 2), ("other", 3), ("last", 4)] {
        sample_png(&temp.path().join(file), seed);
    }
    let result = std::process::Command::new("/usr/bin/python3")
        .env("FGO_TEST_MODE_CLI", env!("CARGO_BIN_EXE_detect-mode"))
        .env("FGO_TEST_REVIEW_CLI", env!("CARGO_BIN_EXE_review-actions"))
        .arg("tests/data/panel_mcp.py")
        .arg(env!("CARGO_BIN_EXE_panel-action"))
        .arg(temp.path())
        .args(only)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn resumed_frame_review_selects_with_the_original_remaining_budget() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for (name, seed) in [("before", 1), ("success", 2), ("list", 3), ("next", 4)] {
        sample_png(&root.join(name), seed);
    }
    let run = |yaml: String| {
        fs::write(
            root.join("job.yaml"),
            yaml.replace("max_stack: 5", "max_stack: 6"),
        )
        .unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_review-actions"))
            .args(["job.yaml", "--frames", "--journal", "offline.sqlite3"])
            .current_dir(root)
            .env("PATH", "/nonexistent")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let first = format!(
        "{}observations:\n  - {{receipt: a, before: before, recheck: before, result: success}}\n",
        include_str!("data/gift-panel.yaml").replace("value: r1", "value: prior")
    );
    let second = format!(
        "{}observations:\n  - {{receipt: b, before: list, recheck: list, result: next}}\n",
        include_str!("data/gift-list.yaml")
            .split_once('\n')
            .unwrap()
            .1
            .replace("image: before", "image: list")
            .replace("image: success", "image: next")
    );
    assert!(run(first.clone()).contains("抽選・受取数 5"));
    // Stack 6 comes first but only stack 5 fits after the previous invocation.
    for job in [second.clone(), first, second] {
        assert!(run(job).contains("抽選・受取数 10"));
    }
}

#[test]
fn gift_limits_follow_fga_inputs_or_name_the_missing_setting() {
    use std::{io::Write, process::Stdio};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for (name, seed) in [("before", 1), ("success", 2)] {
        sample_png(&root.join(name), seed);
    }
    let run = |yaml: &str, update: &str| {
        let path = root.join("task.yaml");
        fs::write(&path, yaml).unwrap();
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_panel-action"))
            .current_dir(root)
            .args(["task.yaml", "--set-gift-limits", update])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(yaml.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let json = out
            .status
            .success()
            .then(|| serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap());
        (json, stderr)
    };
    let policy = |yaml: &str| -> serde_yaml_ng::Value {
        serde_yaml_ng::from_str::<serde_yaml_ng::Value>(yaml).unwrap()["policy"].clone()
    };
    let legacy = include_str!("data/gift-list.yaml");
    let (out, err) = run(legacy, r#"{"max_stack":2,"max_total":100}"#);
    let out = out.unwrap_or_else(|| panic!("{err}"));
    assert_eq!(out["changed"], true);
    assert_eq!(out["item"], "ember");
    let patched = out["yaml"].as_str().unwrap();
    assert_eq!(policy(patched)["max_stack"], 2);
    assert_eq!(policy(patched)["max_total"], 100);
    assert_eq!(policy(patched)["item"], "ember");
    let (again, err) = run(patched, r#"{"max_stack":2,"max_total":100}"#);
    assert_eq!(again.unwrap_or_else(|| panic!("{err}"))["changed"], false);
    assert_eq!(
        run(legacy, r#"{"max_stack":5,"max_total":10}"#).0.unwrap()["changed"],
        false
    );
    for invalid in [
        r#"{"max_stack":0,"max_total":10}"#,
        r#"{"max_stack":2,"max_total":0}"#,
        r#"{"max_stack":2,"max_total":10,"other":1}"#,
    ] {
        assert!(run(legacy, invalid).0.is_none(), "{invalid}");
    }

    let checkbox = legacy
        .replace(
            "      gift_rows:",
            "        selected_total: !choices [{image: before, rect: [138,5,25,22], value: 0}]\n      receive_button: {image: success, rect: [268,5,42,25]}\n      gift_rows:",
        )
        .replace(
            "          button: {image: before, rect: [200,50,60,25]}",
            "          button: {image: before, rect: [200,50,60,25]}\n          checked_button: {image: success, rect: [200,50,60,25]}",
        )
        .replace(
            "          button: {image: before, rect: [200,120,60,25]}",
            "          button: {image: before, rect: [200,120,60,25]}\n          checked_button: {image: success, rect: [200,120,60,25]}",
        )
        .replace(
            "item: !choices [{image: before, rect: [90,48,40,30], value: ember}]",
            "item: !choices [{image: before, rect: [90,48,40,30], value: gold_xp}, {image: success, rect: [90,48,40,30], value: silver_xp}]",
        );
    let mixed = checkbox.replace(
        "policy: {mode: gifts, item: ember, max_stack: 5, max_total: 10}",
        "policy: {mode: gifts, select_gifts: true, max_gift_rows: 2, max_total: 30, items: [{item: silver_xp, max_stack: 4, max_total: 9}, {item: gold_xp, min_stack: 2, max_stack: 5}]}",
    );
    let gold = r#"{"max_stack":3,"max_total":20,"gold_item":"gold_xp"}"#;
    let (out, err) = run(&mixed, gold);
    let out = out.unwrap_or_else(|| panic!("{err}"));
    assert_eq!(
        (out["changed"].clone(), out["item"].clone()),
        (true.into(), "gold_xp".into())
    );
    let patched = policy(out["yaml"].as_str().unwrap());
    let before = policy(&mixed);
    assert_eq!(patched["max_total"], 30);
    assert_eq!(patched["items"][0], before["items"][0]);
    assert_eq!(patched["items"][1]["max_stack"], 3);
    assert_eq!(patched["items"][1]["max_total"], 20);
    assert_eq!(patched["items"][1]["min_stack"], 2);
    let (_, err) = run(&mixed, r#"{"max_stack":3,"max_total":20}"#);
    assert!(err.contains("gold_item"), "{err}");
    let (_, err) = run(&mixed.replace("item: gold_xp", "item: bronze_xp"), gold);
    assert!(err.contains("gold_xp"), "{err}");
    let unregistered = mixed.replace("value: gold_xp}", "value: bronze_xp}");
    let (_, err) = run(&unregistered, gold);
    assert!(err.contains("手本"), "{err}");
    let (_, err) = run(
        &legacy.replace(
            "policy: {mode: gifts, item: ember, max_stack: 5, max_total: 10}",
            "policy: {mode: lottery, event: winter, first_box: 1, max_boxes: 1, max_draws: 10, max_currency: 20, on_full: {item: ember, max_stack: 5, max_total: 5}}",
        ),
        gold,
    );
    assert!(err.contains("mode: gifts"), "{err}");
}
