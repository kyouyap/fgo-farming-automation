use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

const WIDTH: usize = 868;
const HEIGHT: usize = 440;
const SIDE: usize = 16;
const PARTY: (usize, usize, u32) = (620, 56, 1);
const SUPPORT: (usize, usize, u32) = (690, 56, 2);
const TITLE: (usize, usize, u32) = (180, 92, 3);
const BUTTON: (usize, usize, u32) = (680, 319, 4);
const IDENTITY: (usize, usize, u32) = (300, 202, 5);
const SECOND: (usize, usize, u32) = (390, 202, 6);

fn mark(mut seed: u32) -> Vec<u8> {
    (0..SIDE * SIDE)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        })
        .collect()
}

fn write_png(path: &Path, width: usize, height: usize, data: &[u8]) {
    let mut encoder =
        png::Encoder::new(fs::File::create(path).unwrap(), width as u32, height as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(data)
        .unwrap();
}

fn frame(root: &Path, markers: &[(usize, usize, u32)]) {
    let mut data = vec![24; WIDTH * HEIGHT];
    for &(x, y, seed) in markers {
        for (row, line) in mark(seed).chunks_exact(SIDE).enumerate() {
            let start = (y + row) * WIDTH + x;
            data[start..start + SIDE].copy_from_slice(line);
        }
    }
    write_png(&root.join("frame.png"), WIDTH, HEIGHT, &data);
}

fn setup(root: &Path) {
    fs::create_dir_all(root.join(".local/templates")).unwrap();
    fs::write(
        root.join(".local/catalog.json"),
        r#"{"parties":{"p":"party.png"}}"#,
    )
    .unwrap();
    fs::write(
        root.join(".local/templates/preview.json"),
        r#"{"size":[868,440],"viewport":[98,39,697,392],"battle":{"skills":98,"master":98,"cards":86}}"#,
    ).unwrap();
    fs::write(root.join("quest.yaml"), "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\nturns: [{wave: 1, actions: []}]\n").unwrap();
    for (filename, (_, _, seed)) in [
        (".local/party.png", PARTY),
        (".local/templates/preview-party.png", PARTY),
        (".local/templates/preview-support.png", SUPPORT),
        ("title.png", TITLE),
        ("button.png", BUTTON),
        ("identity.png", IDENTITY),
        ("second.png", SECOND),
    ] {
        write_png(&root.join(filename), SIDE, SIDE, &mark(seed));
    }
}

fn panel_fields(policy: &str, screen: &str, fields: &str) -> String {
    format!(
        "job: detect_fixture\npolicy: {policy}\nprofile:\n  size: [868,440]\n  panels:\n    - screen: {screen}\n      title: {{image: title.png, rect: [180,92,16,16]}}\n      button: {{image: button.png, rect: [680,319,16,16]}}\n      fields:\n{fields}"
    )
}

fn panel(root: &Path, policy: &str, screen: &str, key: &str, value: &str) {
    let fields = format!(
        "        {key}: !choices [{{image: identity.png, rect: [300,202,16,16], value: {value}}}]\n"
    );
    fs::write(
        root.join("panel.yaml"),
        panel_fields(policy, screen, &fields),
    )
    .unwrap();
}

fn detect(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_detect-mode"))
        .arg("frame.png")
        .args(args)
        .current_dir(root)
        .output()
        .unwrap()
}

fn json_output(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn assert_refused(output: Output, reason: &str) {
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains(reason), "{error}");
}

#[test]
fn single_saved_frame_suggests_only_the_positively_matched_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    setup(root);
    let candidates = ["--quest", "quest.yaml", "--panel", "panel.yaml"];
    for (policy, screen, key, value, mode) in [
        (
            "{mode: friend_points, pool: normal, max_draws: 10, max_points: 2000}",
            "friend_points_result",
            "pool",
            "normal",
            "friend_points",
        ),
        (
            "{mode: lottery, event: test_event, first_box: 1, max_boxes: 1, max_draws: 10, max_currency: 20}",
            "lottery",
            "event",
            "test_event",
            "lottery",
        ),
        (
            "{mode: gifts, item: ember, max_stack: 5, max_total: 10}",
            "gift",
            "item",
            "ember",
            "gifts",
        ),
    ] {
        panel(root, policy, screen, key, value);
        frame(root, &[TITLE, BUTTON, IDENTITY]);
        assert_eq!(
            json_output(detect(root, &candidates)),
            json!({"mode":mode, "screen":screen, "profile":"panel.yaml"})
        );
    }
    frame(root, &[PARTY]);
    assert_eq!(
        json_output(detect(root, &candidates)),
        json!({"mode":"battle", "screen":"party", "profile":"quest.yaml"})
    );
    assert!(!root.join(".local/runs.sqlite3").exists());
    assert!(!root.join(".local/actions").exists());
}

#[test]
fn distinguish_an_identification_profile_from_a_valid_task() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    setup(root);
    panel(
        root,
        "{mode: gifts, item: ember, max_stack: 5, max_total: 10}",
        "gift",
        "item",
        "ember",
    );
    frame(root, &[TITLE, BUTTON, IDENTITY]);
    let path = root.join("panel.yaml");
    let config = fs::read_to_string(&path).unwrap();
    let detect_panel = || detect(root, &["--panel", "panel.yaml"]);
    fs::write(&path, config.split_once('\n').unwrap().1).unwrap();
    assert_eq!(json_output(detect_panel())["recognition_only"], true);
    for bad in ["job: ../bad", "job: null", "job: valid\nunexpected: field"] {
        fs::write(&path, config.replace("job: detect_fixture", bad)).unwrap();
        let output = detect_panel();
        assert!(!output.status.success(), "unexpected task: {bad}");
        assert_refused(output, "周回外の設定");
    }
}

#[test]
fn enhancement_submode_uses_the_visual_target_in_a_registered_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    setup(root);
    for (kind, mode) in [
        ("servant", "servant_enhance"),
        ("skill", "skill_enhance"),
        ("craft_essence", "craft_essence_enhance"),
    ] {
        let slot = if kind == "skill" { ", slot: 2" } else { "" };
        let fields = format!(
            "        target: !group\n          kind: !choices [{{image: identity.png, rect: [300,202,16,16], value: {kind}}}]\n          id: !choices [{{image: second.png, rect: [390,202,16,16], value: test_id}}]\n"
        );
        let fields = if kind == "skill" {
            fields
                + "          slot: !choices [{image: second.png, rect: [390,202,16,16], value: 2}]\n"
        } else {
            fields
        };
        let policy = format!(
            "{{mode: enhance, target: {{kind: {kind}, id: test_id{slot}}}, goal: 2, max_qp: 10, materials: {{}}}}"
        );
        fs::write(
            root.join("panel.yaml"),
            panel_fields(&policy, "enhance", &fields),
        )
        .unwrap();
        frame(root, &[TITLE, BUTTON, IDENTITY, SECOND]);
        assert_eq!(
            json_output(detect(root, &["--panel", "panel.yaml"])),
            json!({"mode":mode, "screen":"enhance", "profile":"panel.yaml"})
        );
    }
}

#[test]
fn unknown_partial_or_overlapping_screens_emit_no_suggestion() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    setup(root);
    let policy = "{mode: gifts, item: ember, max_stack: 5, max_total: 10}";
    panel(root, policy, "gift", "item", "ember");
    let candidates = ["--quest", "quest.yaml", "--panel", "panel.yaml"];
    for (markers, error) in [
        (&[][..], "登録済みの画面に一致しません"),
        (&[TITLE, IDENTITY], "missing action button"),
        (&[TITLE, BUTTON], "登録した画面の項目を読み取れません"),
        (
            &[PARTY, TITLE, BUTTON, IDENTITY],
            "複数の設定に一致しました",
        ),
        (
            &[PARTY, SUPPORT, TITLE, BUTTON, IDENTITY],
            "複数の画面の目印が重なって",
        ),
    ] {
        frame(root, markers);
        assert_refused(detect(root, &candidates), error);
    }
    frame(root, &[TITLE, BUTTON, IDENTITY]);
    fs::copy(root.join("panel.yaml"), root.join("another.yaml")).unwrap();
    assert_refused(
        detect(root, &["--panel", "panel.yaml", "--panel", "another.yaml"]),
        "複数の設定に一致しました",
    );
    let yaml = fs::read_to_string(root.join("panel.yaml")).unwrap();
    let duplicate = yaml.split_once("  panels:\n").unwrap().1;
    fs::write(root.join("another.yaml"), format!("{yaml}{duplicate}")).unwrap();
    assert_refused(
        detect(root, &["--panel", "another.yaml"]),
        "multiple panels",
    );
    panel(
        root,
        "{mode: gifts, item: different, max_stack: 5, max_total: 10}",
        "gift",
        "item",
        "ember",
    );
    assert_refused(detect(root, &candidates), "登録済みのモードと一致しません");
}

#[test]
fn saved_support_list_suggests_image_crops_only_on_request() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    setup(root);
    let upstream = Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/upstream");
    std::os::unix::fs::symlink(&upstream, root.join(".local/upstream")).unwrap();
    fs::copy(
        upstream.join("mash/sidecar/cv-code/tests/test_data/screenshots/support/jp_select.png"),
        root.join("frame.png"),
    )
    .unwrap();
    let quest = root.join("quest.yaml");
    let yaml = fs::read_to_string(&quest)
        .unwrap()
        .replace("mirrored: true", "mirrored: false");
    fs::write(&quest, yaml).unwrap();

    for (args, mode) in [
        (&["--quest", "quest.yaml"][..], "battle"),
        (
            &["--quest", "quest.yaml", "--support-images"],
            "support_image_maker",
        ),
    ] {
        assert_eq!(
            json_output(detect(root, args)),
            json!({"mode":mode, "screen":"support", "profile":"quest.yaml"})
        );
    }
}

#[test]
#[ignore = "requires private JP frames and FGO_REFERENCE_FRAMES"]
fn archived_suggestions_match_the_monitor_cli() {
    let manifest = fs::read_to_string(std::env::var("FGO_REFERENCE_FRAMES").unwrap()).unwrap();
    let root = std::env::var("FGO_REFERENCE_ROOT").unwrap_or_else(|_| ".".to_owned());
    let mut counts = [0usize; 3];
    for (index, line) in manifest.lines().enumerate() {
        let case: Value = serde_json::from_str(line).unwrap();
        let expected = case["expected"]["screen"].as_str().unwrap();
        let path = Path::new(&root).join(case["frame"].as_str().unwrap());
        let path = path.canonicalize().expect("missing archived frame");
        let output = Command::new(env!("CARGO_BIN_EXE_detect-mode"))
            .current_dir(&root)
            .arg(path)
            .args(["--quest", "examples/lancer-vi.yaml", "--support-images"])
            .output()
            .unwrap();
        if expected == "unknown" {
            assert!(
                !output.status.success() && output.stdout.is_empty(),
                "frame {index}"
            );
            counts[0] += 1;
            continue;
        }
        assert!(output.status.success(), "no suggestion on frame {index}");
        let suggestion: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(suggestion["screen"], expected, "frame {index}");
        let mode = if expected == "support" {
            counts[1] += 1;
            "support_image_maker"
        } else {
            counts[2] += 1;
            "battle"
        };
        assert_eq!(suggestion["mode"], mode, "frame {index}");
        assert_eq!(suggestion["profile"], "examples/lancer-vi.yaml");
    }
    assert!(
        counts.iter().all(|n| *n > 0),
        "include rejected, support and battle frames"
    );
}

#[test]
fn debug_regions_compare_visible_marks_without_exporting_values_or_selecting_a_mode() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    setup(root);
    let args = ["--panel", "panel.yaml", "--debug-regions"];
    let fields = "        pool: !choices [{image: identity.png, rect: [300,202,16,16], value: private_label}, {image: second.png, rect: [390,202,16,16], value: another_label}]\n";
    let spec = panel_fields("{}", "friend_points", fields).replace(
        "      fields:",
        "      reject: [{image: second.png, rect: [390,202,16,16]}]\n      fields:",
    );
    fs::write(root.join("panel.yaml"), &spec).unwrap();
    frame(root, &[TITLE, BUTTON, IDENTITY]);
    let result = json_output(detect(root, &args));
    assert_eq!(result["size"], json!([868, 440]));
    assert!(!result.to_string().contains("private_label"));
    assert!(result.get("mode").is_none());
    assert_eq!(result["sha256"].as_str().unwrap().len(), 64);
    let regions = &result["panels"][0]["regions"];
    assert_eq!(regions[0]["status"], "matched");
    assert_eq!(regions[0]["rect"], json!([180, 92, 16, 16]));
    assert_eq!(regions[1]["status"], "matched");
    assert_eq!(regions[2]["status"], "unchecked");
    assert_eq!(regions[3]["status"], "matched");
    assert_eq!(regions[4]["status"], "unchecked");
    frame(root, &[TITLE, IDENTITY, SECOND]);
    let conflict = json_output(detect(root, &args));
    let regions = &conflict["panels"][0]["regions"];
    assert_eq!(regions[1]["status"], "missing");
    for i in 2..=4 {
        assert_eq!(regions[i]["status"], "conflict");
    }
    assert_ne!(result["sha256"], conflict["sha256"]);
    write_png(
        &root.join("frame.png"),
        WIDTH * 2,
        HEIGHT * 2,
        &vec![24; WIDTH * HEIGHT * 4],
    );
    let scaled = json_output(detect(root, &args));
    assert_eq!(scaled["size"], json!([1736, 880]));
    assert_eq!(
        scaled["panels"][0]["regions"][0]["rect"],
        json!([360, 184, 32, 32])
    );
    assert!(
        !detect(
            root,
            &[
                "--panel",
                "panel.yaml",
                "--panel",
                "panel.yaml",
                "--debug-regions"
            ]
        )
        .status
        .success()
    );
    assert!(
        !detect(root, &["--quest", "quest.yaml", "--debug-regions"])
            .status
            .success()
    );
    assert!(!root.join(".local/actions").exists());
}

#[test]
fn region_preview_flags_overlapping_titles_and_never_connects() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    setup(root);
    let args = ["--panel", "panel.yaml", "--debug-regions"];
    let spec = panel_fields(
        "{}",
        "gift",
        "        target: !group {item: !choices [{image: identity.png, rect: [300,202,16,16], value: private}]}\n",
    );
    let spec = format!(
        "{}    - screen: {}",
        spec,
        spec.split_once("    - screen: ").unwrap().1
    );
    fs::write(root.join("panel.yaml"), &spec).unwrap();
    frame(root, &[TITLE, BUTTON, IDENTITY]);
    let report = json_output(detect(root, &args));
    for panel in report["panels"].as_array().unwrap() {
        assert_eq!(panel["regions"][0]["status"], "conflict");
        assert_eq!(panel["regions"][2]["status"], "matched");
        assert!(
            panel["regions"][2]["label"]
                .as_str()
                .unwrap()
                .contains("target.item")
        );
    }
    let output = Command::new(env!("CARGO_BIN_EXE_detect-mode"))
        .args(args)
        .arg("--live")
        .current_dir(root)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    fs::write(
        root.join("panel.yaml"),
        spec.replace("[180,92,16,16]", "[859,92,16,16]"),
    )
    .unwrap();
    let output = detect(root, &args);
    assert!(!output.status.success() && output.stdout.is_empty());
}

#[test]
fn overlay_rejects_ambiguous_checkbox_and_unreadable_choice() {
    use sha2::{Digest, Sha256};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    setup(root);
    frame(root, &[TITLE, BUTTON, IDENTITY]);
    let args = ["--panel", "panel.yaml", "--debug-regions"];
    let spec = panel_fields(
        "{}",
        "gift_list",
        "        pool: !choices [{image: identity.png, rect: [300,202,16,16], value: private}]\n",
    )
    .replace(
        "      fields:",
        r#"      gift_rows:
        - band: [200,230]
          button: &box {image: identity.png, rect: [300,202,16,16]}
          checked_button: *box
          fields: {}
      candidates:
        - slot: [300,202,16,16]
          button: *box
          selected_button: *box
          fields: {}
      fields:"#,
    );
    let yaml = root.join("panel.yaml");
    fs::write(&yaml, &spec).unwrap();
    let report = json_output(detect(root, &args));
    for i in 3..7 {
        assert_eq!(report["panels"][0]["regions"][i]["status"], "conflict");
    }
    assert_eq!(
        report["task_sha256"],
        format!("{:x}", Sha256::digest(spec.as_bytes()))
    );
    fs::write(
        &yaml,
        spec.replace("button.png, rect: [680,319", "title.png, rect: [180,92"),
    )
    .unwrap();
    let overlap = json_output(detect(root, &args));
    for i in 0..2 {
        assert_eq!(overlap["panels"][0]["regions"][i]["status"], "conflict");
    }
    fs::write(&yaml, spec.replace("value: private", "value: [private]")).unwrap();
    assert!(!detect(root, &args).status.success());
}

#[test]
fn live_diagram_rejects_mixed_inputs_before_connecting() {
    let tmp = tempfile::tempdir().unwrap();
    for extra in [
        &["saved.png"][..],
        &["--live"][..],
        &["--debug-regions"][..],
        &["--quest", "quest.yaml"][..],
        &["--root", "private"][..],
        &["--panel", "another.yaml"][..],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_detect-mode"))
            .args(["--live-regions", "--panel", "first.yaml"])
            .args(extra)
            .current_dir(tmp.path())
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(if extra[0] == "--panel" { 1 } else { 2 }),
            "{extra:?}"
        );
        assert!(output.stdout.is_empty());
    }
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn padded_panel_keeps_click_and_overlay_in_outer_window_pixels() {
    use fgo::native_vision::panel::Profile;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    setup(root);
    panel(
        root,
        "{mode: gifts, item: ember, max_stack: 5, max_total: 10}",
        "gift",
        "item",
        "ember",
    );
    let path = root.join("panel.yaml");
    let spec = fs::read_to_string(&path).unwrap().replace(
        "  panels:",
        "  mirror_canvas: {window: [960,500], crop: [33,21,868,440]}\n  panels:",
    );
    fs::write(&path, &spec).unwrap();
    let file = root.join("frame.png");
    for scale in [1, 2] {
        let width = 960 * scale;
        let height = 500 * scale;
        let mut pixels = vec![24; width * height];
        for (x, y, seed) in [TITLE, BUTTON, IDENTITY] {
            let marker = mark(seed);
            for dy in 0..SIDE * scale {
                for dx in 0..SIDE * scale {
                    pixels[((21 + y) * scale + dy) * width + (33 + x) * scale + dx] =
                        marker[(dy / scale) * SIDE + dx / scale];
                }
            }
        }
        write_png(&file, width, height, &pixels);
        let args = ["--panel", "panel.yaml"];
        assert_eq!(json_output(detect(root, &args))["mode"], "gifts");
        let overlay = json_output(detect(root, &["--panel", "panel.yaml", "--debug-regions"]));
        assert_eq!(overlay["size"], json!([width, height]));
        assert_eq!(
            overlay["panels"][0]["regions"][1]["rect"],
            json!([713 * scale, 340 * scale, 16 * scale, 16 * scale])
        );
        let config: serde_yaml_ng::Value = serde_yaml_ng::from_str(&spec).unwrap();
        let profile: Profile = serde_yaml_ng::from_value(config["profile"].clone()).unwrap();
        let read = profile
            .reader(root)
            .read(&fs::read(&file).unwrap())
            .unwrap();
        assert_eq!(read.size, [width, height]);
        assert_eq!(
            read.button_pixels(),
            [(721 * scale) as f64, (348 * scale) as f64]
        );
    }
    for bad in ["955,21,868,440", "33,21,866,440", "33,21,0,440"] {
        fs::write(&path, spec.replace("33,21,868,440", bad)).unwrap();
        let out = detect(root, &["--panel", "panel.yaml", "--debug-regions"]);
        assert!(!out.status.success() && out.stdout.is_empty());
    }
}
