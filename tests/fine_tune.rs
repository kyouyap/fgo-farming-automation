//! A Fine-Tune game area moves every tap by the left and top margins only.
use fgo::{
    Intent,
    config::{MirrorCanvas, Quest, parse},
    mirror::guard,
    vision::Observation,
};
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn fine_tune(request: &Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_fgo"))
        .arg("fga-fine-tune")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.to_string().as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn quest(fragment: &str) -> Quest {
    parse(&format!(
        "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {{}}\n{fragment}turns: [{{wave: 1, actions: []}}]\n"
    ))
    .unwrap()
}

/// The support list as in the calibrated-crop test of `src/mirror.rs`.
fn support(points: [u32; 2], pixels: [u32; 2], rect: [u32; 4]) -> Observation {
    serde_json::from_value(json!({
        "id": 1,
        "screen": "support",
        "scroll_position": 200,
        "capture_origins": {"skills": 43, "master": 117, "cards": 86},
        "rows": [{"y": 0.4}],
        "geometry": {"rect": rect, "window": 1, "points_size": points, "pixels": pixels}
    }))
    .unwrap()
}

fn taps(before: &Observation) -> Vec<[u64; 2]> {
    let mut next = before.clone();
    next.id += 1;
    [Intent::ScrollTop, Intent::Pick(0)]
        .into_iter()
        .map(|intent| {
            let tap = guard(before, &next, intent).unwrap();
            ["x", "y"].map(|axis| tap.arguments()[axis].as_u64().unwrap())
        })
        .collect()
}

/// Every tap lands on the uncalibrated target moved by the crop's left and top.
fn assert_same_targets(canvas: MirrorCanvas) {
    let base = taps(&support([868, 440], [868, 440], [98, 39, 697, 392]));
    let [left, top, width, height] = canvas.crop;
    assert_eq!([width, height], [868, 440], "{canvas:?}");
    for scale in [1, 2] {
        let [w, h] = canvas.window;
        let mut obs = support(
            [w, h],
            [w * scale, h * scale],
            [
                (left + 98) * scale,
                (top + 39) * scale,
                697 * scale,
                392 * scale,
            ],
        );
        obs.mirror_canvas = Some(canvas.resolve(obs.geometry.pixels).unwrap());
        let expected = base
            .iter()
            .map(|[x, y]| [x + u64::from(left), y + u64::from(top)])
            .collect::<Vec<_>>();
        assert_eq!(taps(&obs), expected, "{canvas:?} at {scale}x");
    }
}

#[test]
fn custom_margins_move_taps_by_left_and_top_only() {
    for [left, top, right, bottom] in [
        [0, 0, 0, 0],
        [76, 32, 80, 40],
        [0, 0, 156, 72],
        [120, 0, 0, 0],
        [0, 60, 0, 0],
        [13, 7, 151, 65],
    ] {
        let window = [left + 868 + right, top + 440 + bottom];
        let request = json!({
            "similarity": {"minimum": null, "mlb": null, "stage_counter": null, "np_card_type": null, "np_card_detection": null},
            "timing": {"wait_percent": 100, "skill_ms": null, "before_turn_ms": 450, "before_cards_ms": 1600,
                       "after_swap_ms": 450, "servant_details_wait_ms": 500, "tap_ms": 0, "swipe_ms": 0,
                       "raid_turn_delay_secs": 0},
            "game_area": {"left": left, "top": top, "right": right, "bottom": bottom},
            "record_screen": false,
            "base_yaml": format!("mirror_canvas: {{window: [{}, {}], crop: [0, 0, 868, 440]}}\n", window[0], window[1])
        });
        let report = fine_tune(&request);
        assert_eq!(report["rejections"], json!([]), "{report}");
        assert_eq!(report["game_area"]["source"], "custom");
        assert_eq!(
            report["game_area"]["margins"],
            json!([left, top, right, bottom])
        );
        let canvas = quest(report["yaml"].as_str().unwrap())
            .mirror_canvas
            .unwrap();
        assert_eq!(canvas.window, window);
        assert_eq!(canvas.crop, [left, top, 868, 440]);
        assert_same_targets(canvas);
    }
}

#[test]
fn swift_generated_canvas_taps_the_same_target() {
    let yaml = match std::env::var_os("FGA_TEST_FINE_TUNE_YAML") {
        Some(path) => std::fs::read_to_string(path).unwrap(),
        None => "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\nmirror_canvas: {window: [1024, 512], crop: [76, 32, 868, 440]}\nturns: [{wave: 1, actions: []}]\n".into(),
    };
    let canvas = parse(&yaml).unwrap().mirror_canvas.unwrap();
    assert_same_targets(canvas);
}
