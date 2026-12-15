use fgo::native_vision::panel::Profile;
use std::{fs, path::Path};

const ROOT: &str = ".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots";

fn profile() -> Profile {
    serde_yaml_ng::from_str(r#"
size: [1920, 1080]
panels:
  - screen: friend_points
    title: {image: friend_point_summon/confirmation_regular.png, rect: [762, 653, 380, 83]}
    button: {image: friend_point_summon/confirmation_regular.png, rect: [1110, 805, 302, 69]}
    fields:
      pool:
        !choices
          - {value: regular, image: friend_point_summon/confirmation_regular.png, rect: [643, 313, 602, 130]}
          - {value: limited, image: friend_point_summon/confirmation_limited.png, rect: [623, 330, 670, 90]}
      cost: !digits [850, 182, 175, 54]
      points: !digits [932, 525, 266, 51]
      balance_after: !digits [996, 574, 265, 51]
"#).unwrap()
}

#[test]
fn real_confirmations_distinguish_pool_and_reject_missing_capacity() {
    let root = Path::new(ROOT);
    let profile = profile();
    let mut p = profile.reader(root);
    for pool in ["regular", "limited"] {
        let image =
            fs::read(root.join(format!("friend_point_summon/confirmation_{pool}.png"))).unwrap();
        let panel = p.read(&image).unwrap();
        assert_eq!(panel.fields["pool"], pool);
        if pool == "regular" {
            assert_eq!(panel.fields["cost"], 20000);
            assert_eq!(panel.fields["points"], 56432355);
            assert_eq!(panel.fields["balance_after"], 56412355);
        }
        assert!(panel.checked().is_err());
    }
    for other in [
        "friend_point_summon/home_limited.png",
        "enhancement/craft_essence/confirm.png",
    ] {
        assert!(p.read(&fs::read(root.join(other)).unwrap()).is_err());
    }
}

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
fn enhancement_outcomes_keep_gross_debits_and_resume_actual_progress() {
    mock_panel_actions(Some("enhancement-outcomes"));
}

#[test]
fn ce_bomb_allowlist_repeats_only_from_a_verified_base_list() {
    mock_panel_actions(Some("ce-repeat"));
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
