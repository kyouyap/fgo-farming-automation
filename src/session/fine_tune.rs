//! Offline adapter from the monitor's Fine-Tune controls to engine-typed YAML and the
//! values the engine actually uses. Every reported value is read back from the
//! generated fragment through the engine's own types.
use super::recording::screen::{FRAME_MS, MAX_FRAMES, RUN_FILES, SIZE};
use crate::config::{MirrorCanvas, RecordScope, RecordWindow, Similarity, Timing};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{fmt::Write as _, io::Read};

/// Each similarity key with the engine's own default for every check it can
/// raise, as written at the call sites. `minimum` also raises every other check.
const SIMILARITY: [(&str, &[(&str, f64)]); 5] = [
    (
        "minimum",
        &[
            ("登録済みサポート画像", 0.98),
            ("通常・報酬礼装の識別", 0.85),
        ],
    ),
    ("mlb", &[("礼装の最大解放マーク", 0.70)]),
    (
        "stage_counter",
        &[
            ("ミラーリングのWave・ターン数字", 0.985),
            ("初回数字の背景補正後の照合", 0.975),
            ("初回数字の補正前の照合", 0.965),
            ("Wave 2・3の背景補正後の照合", 0.985),
            ("Wave 2・3の補正前の照合", 0.972),
            ("演出中のWave数字", 0.93),
            ("演出中のターン数字", 0.85),
            ("演出中の戦闘表示", 0.94),
            ("演出中のターン文字", 0.98),
            ("通常表示のWave文字", 0.95),
            ("通常表示のターン文字", 0.90),
            ("数字が読めない戦闘のWave表示の追跡", 0.85),
        ],
    ),
    (
        "np_card_type",
        &[
            ("ミラーリングの宝具カード色", 0.95),
            ("サーヴァント詳細の宝具色", 0.97),
        ],
    ),
    (
        "np_card_detection",
        &[("ミラーリングの宝具", 0.86), ("通常表示の宝具", 0.94)],
    ),
];
const THRESHOLDS: [fn(Similarity, f64) -> f64; 5] = [
    Similarity::minimum,
    Similarity::mlb,
    Similarity::stage_counter,
    Similarity::np_card_type,
    Similarity::np_card_detection,
];
const MASTER_SKILL_MS: u16 = 2300;
const MAX_REQUEST_BYTES: u64 = 2 * 1024 * 1024;

fn servant_skill_ms(mirrored: bool) -> u16 {
    if mirrored { 100 } else { 450 }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    similarity: SimilarityRequest,
    timing: TimingRequest,
    game_area: Option<Margins>,
    record_screen: bool,
    base_yaml: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SimilarityRequest {
    minimum: Option<i64>,
    mlb: Option<i64>,
    stage_counter: Option<i64>,
    np_card_type: Option<i64>,
    np_card_detection: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimingRequest {
    wait_percent: i64,
    skill_ms: Option<i64>,
    before_turn_ms: i64,
    before_cards_ms: i64,
    after_swap_ms: i64,
    servant_details_wait_ms: i64,
    tap_ms: i64,
    swipe_ms: i64,
    raid_turn_delay_secs: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Margins {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

#[derive(Deserialize)]
struct Base {
    mirror_canvas: Option<MirrorCanvas>,
}

/// The fragment as the engine reads it. Other quest keys are ignored.
#[derive(Deserialize)]
struct Fragment {
    #[serde(default)]
    mirrored: bool,
    #[serde(default)]
    similarity: Similarity,
    #[serde(default)]
    timing: Timing,
    mirror_canvas: Option<MirrorCanvas>,
    #[serde(default)]
    record_screen: bool,
    record_window: Option<RecordWindow>,
    #[serde(default)]
    record_scope: RecordScope,
    #[serde(default)]
    diagnostic_frames: u8,
}

#[derive(Serialize)]
struct Report {
    yaml: String,
    rejections: Vec<Rejection>,
    similarity: Vec<SimilarityRow>,
    np_color_check: bool,
    timing: TimingReport,
    game_area: GameArea,
    recording: Recording,
}

#[derive(Serialize)]
struct Rejection {
    field: String,
    message: String,
}

#[derive(Serialize)]
struct SimilarityRow {
    key: &'static str,
    configured: Option<u8>,
    effect: &'static str,
    targets: Vec<Target>,
}

#[derive(Serialize)]
struct Target {
    label: &'static str,
    default_percent: f64,
    effective_percent: f64,
}

#[derive(Serialize)]
struct TimingReport {
    wait_percent: u16,
    rows: Vec<TimingRow>,
}

#[derive(Serialize)]
struct TimingRow {
    key: &'static str,
    label: String,
    configured_ms: Option<u32>,
    effective_ms: u32,
}

#[derive(Serialize)]
struct GameArea {
    source: &'static str,
    window: Option<[u32; 2]>,
    crop: Option<[u32; 4]>,
    margins: Option<[u32; 4]>,
}

#[derive(Serialize)]
struct Recording {
    enabled: bool,
    scope: &'static str,
    window: &'static str,
    diagnostic_frames: u8,
    summary: String,
}

pub(crate) fn run(input: impl Read) -> Result<String> {
    let mut bytes = Vec::new();
    input.take(MAX_REQUEST_BYTES + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_REQUEST_BYTES,
        "Fine-Tune の設定が大きすぎます"
    );
    let request: Request =
        serde_json::from_slice(&bytes).context("Fine-Tune の設定を読み取れません")?;
    Ok(serde_json::to_string(&compile(request)?)?)
}

fn compile(request: Request) -> Result<Report> {
    let mut rejections = Vec::new();
    let mut reject = |field: String, message: String| rejections.push(Rejection { field, message });
    let mut yaml = String::new();

    let s = &request.similarity;
    let requested = [
        s.minimum,
        s.mlb,
        s.stage_counter,
        s.np_card_type,
        s.np_card_detection,
    ];
    let mut lines = String::new();
    for ((key, _), value) in SIMILARITY.iter().zip(requested) {
        let Some(value) = value else { continue };
        if serde_yaml_ng::from_str::<Similarity>(&format!("{key}: {value}")).is_ok() {
            writeln!(lines, "  {key}: {value}")?;
        } else {
            reject(format!("similarity.{key}"), out_of_range(value, "1〜100%"));
        }
    }
    if !lines.is_empty() {
        yaml.push_str("similarity:\n");
        yaml.push_str(&lines);
    }

    let t = &request.timing;
    let engine = Timing::default();
    let mut lines = String::new();
    for (key, value, default) in [
        (
            "wait_percent",
            Some(t.wait_percent),
            Some(engine.wait_percent),
        ),
        ("skill_ms", t.skill_ms, None),
        (
            "before_turn_ms",
            Some(t.before_turn_ms),
            Some(engine.before_turn_ms),
        ),
        (
            "before_cards_ms",
            Some(t.before_cards_ms),
            Some(engine.before_cards_ms),
        ),
        (
            "after_swap_ms",
            Some(t.after_swap_ms),
            Some(engine.after_swap_ms),
        ),
        (
            "servant_details_wait_ms",
            Some(t.servant_details_wait_ms),
            Some(engine.servant_details_wait_ms),
        ),
        (
            "raid_turn_delay_secs",
            Some(t.raid_turn_delay_secs),
            Some(engine.raid_turn_delay_secs.into()),
        ),
    ] {
        let Some(value) = value else { continue };
        if !engine_accepts(&format!("{key}: {value}")) {
            let range = match key {
                "wait_percent" => "25〜300%",
                "raid_turn_delay_secs" => "0〜60秒",
                _ => "0〜5000ms",
            };
            reject(format!("timing.{key}"), out_of_range(value, range));
        } else if Some(value) != default.map(i64::from) {
            writeln!(lines, "  {key}: {value}")?;
        }
    }
    let mut gestures = String::new();
    for (key, value, swipe) in [("tap_ms", t.tap_ms, false), ("swipe_ms", t.swipe_ms, true)] {
        if !engine_accepts(&format!("gestures: {{{key}: {value}}}")) {
            reject(
                format!("timing.gestures.{key}"),
                out_of_range(value, "0〜5000ms"),
            );
        } else if value != i64::from(engine.gestures.milliseconds(swipe)) {
            writeln!(gestures, "    {key}: {value}")?;
        }
    }
    if !gestures.is_empty() {
        lines.push_str("  gestures:\n");
        lines.push_str(&gestures);
    }
    if !lines.is_empty() {
        yaml.push_str("timing:\n");
        yaml.push_str(&lines);
    }

    let base = base_canvas(request.base_yaml.as_deref());
    let source = match (&request.game_area, base) {
        (_, Err(message)) => {
            reject("game_area".into(), message);
            Err(())
        }
        (None, Ok(canvas)) => Ok(canvas.map(|canvas| ("base", canvas))),
        (Some(_), Ok(None)) => {
            let message = if request.base_yaml.is_some() {
                "ベースYAMLに mirror_canvas（キャリブレーション）がないため、カスタムの余白を適用できません"
            } else {
                "周回設定にベースYAMLがないため、カスタムの余白を適用できません"
            };
            reject("game_area".into(), message.into());
            Err(())
        }
        (Some(margins), Ok(Some(base))) => match custom_canvas(margins, base) {
            Ok(canvas) => {
                let [w, h] = canvas.window;
                let [x, y, cw, ch] = canvas.crop;
                writeln!(
                    yaml,
                    "mirror_canvas: {{window: [{w}, {h}], crop: [{x}, {y}, {cw}, {ch}]}}"
                )?;
                Ok(Some(("custom", canvas)))
            }
            Err(message) => {
                reject("game_area".into(), message);
                Err(())
            }
        },
    };

    if request.record_screen {
        yaml.push_str("record_screen: true\n");
    }

    // The monitor always generates a mirrored quest, which decides the
    // servant skill default and admits mirror_canvas.
    let fragment: Fragment = serde_yaml_ng::from_str(&format!("mirrored: true\n{yaml}"))
        .context("生成したYAMLを読み直せません")?;
    fragment.timing.validate()?;

    let unset = |source| GameArea {
        source,
        window: None,
        crop: None,
        margins: None,
    };
    let game_area = match source {
        Err(()) => unset("rejected"),
        Ok(None) => unset("none"),
        Ok(Some((source, base))) => {
            let canvas = if source == "custom" {
                fragment
                    .mirror_canvas
                    .context("生成したYAMLに mirror_canvas がありません")?
            } else {
                base
            };
            let [w, h] = canvas.window;
            let [x, y, cw, ch] = canvas.crop;
            GameArea {
                source,
                window: Some(canvas.window),
                crop: Some(canvas.crop),
                margins: Some([x, y, w.saturating_sub(x + cw), h.saturating_sub(y + ch)]),
            }
        }
    };

    Ok(Report {
        similarity: similarity_rows(fragment.similarity),
        np_color_check: fragment.similarity.checks_np_type(),
        timing: timing_report(&fragment, &rejections),
        game_area,
        recording: recording(&fragment),
        yaml,
        rejections,
    })
}

/// A wait is accepted exactly when the engine's `timing` block accepts it.
fn engine_accepts(timing: &str) -> bool {
    serde_yaml_ng::from_str::<Timing>(timing).is_ok_and(|timing| timing.validate().is_ok())
}

fn out_of_range(value: i64, range: &str) -> String {
    format!("{value} は範囲外です。{range}の整数で指定してください")
}

/// The base YAML's calibrated canvas, checked as `fgo check` checks it.
fn base_canvas(base_yaml: Option<&str>) -> Result<Option<MirrorCanvas>, String> {
    let Some(text) = base_yaml else {
        return Ok(None);
    };
    let canvas = serde_yaml_ng::from_str::<Base>(text)
        .map_err(|_| "ベースYAMLの mirror_canvas を読み取れません".to_owned())?
        .mirror_canvas;
    if let Some(canvas) = canvas {
        canvas
            .resolve(canvas.window)
            .map_err(|error| format!("ベースYAMLの{error}"))?;
    }
    Ok(canvas)
}

/// Shrink the calibrated window by the four margins.
fn custom_canvas(margins: &Margins, base: MirrorCanvas) -> Result<MirrorCanvas, String> {
    let [w, h] = base.window;
    let [left, top, right, bottom] =
        [margins.left, margins.top, margins.right, margins.bottom].map(|m| u32::try_from(m).ok());
    let inner = |outer: u32, a: Option<u32>, b: Option<u32>| {
        outer
            .checked_sub(a?)?
            .checked_sub(b?)
            .filter(|&size| size > 0)
    };
    let (Some(x), Some(y), Some(width), Some(height)) =
        (left, top, inner(w, left, right), inner(h, top, bottom))
    else {
        return Err(format!(
            "余白は0以上で、左右・上下の合計がキャリブレーションしたウインドウ（{w}×{h}）より小さくなるよう指定してください"
        ));
    };
    let canvas = MirrorCanvas {
        window: base.window,
        crop: [x, y, width, height],
    };
    canvas
        .resolve(canvas.window)
        .map_err(|error| format!("この余白ではゲーム画面の縦横比になりません（{error}）"))?;
    Ok(canvas)
}

fn percent(fraction: f64) -> f64 {
    (fraction * 1000.0).round() / 10.0
}

/// A set key's effect counts the checks it raises: those that would run lower
/// with only that key removed. `minimum` raises every check, the other keys
/// only their own.
fn similarity_rows(similarity: Similarity) -> Vec<SimilarityRow> {
    let own_checks = |index: usize| {
        SIMILARITY[index]
            .1
            .iter()
            .map(move |&(_, default)| (THRESHOLDS[index], default))
    };
    let configured = similarity.configured();
    SIMILARITY
        .iter()
        .zip(THRESHOLDS)
        .enumerate()
        .map(|(index, (&(key, targets), threshold))| {
            let removed = similarity.without(index);
            let counted = if index == 0 { 0..5 } else { index..index + 1 };
            let checks = counted.flat_map(own_checks).collect::<Vec<_>>();
            let raised = checks
                .iter()
                .filter(|&&(check, default)| {
                    percent(check(removed, default)) < percent(check(similarity, default))
                })
                .count();
            let effect = match configured[index] {
                None => "default",
                Some(_) if raised == 0 => "none",
                Some(_) if raised == checks.len() => "all",
                Some(_) => "partial",
            };
            SimilarityRow {
                key,
                configured: configured[index],
                effect,
                targets: targets
                    .iter()
                    .map(|&(label, default)| Target {
                        label,
                        default_percent: percent(default),
                        effective_percent: percent(threshold(similarity, default)),
                    })
                    .collect(),
            }
        })
        .collect()
}

fn timing_report(fragment: &Fragment, rejections: &[Rejection]) -> TimingReport {
    let t = fragment.timing;
    let ms = |value: u16| u32::try_from(t.scaled(value).as_millis()).unwrap_or(u32::MAX);
    let applied = |field: &str, value: Option<u16>| {
        value
            .filter(|_| rejections.iter().all(|r| r.field != field))
            .map(u32::from)
    };
    let skill = if fragment.mirrored && t.skip_skill {
        "（演出スキップ有効時は、演出を確認できればこの待機を待たずに進む）"
    } else {
        ""
    };
    let mut rows = vec![
        TimingRow {
            key: "before_turn_ms",
            label: "ターン開始前（各ターン最初の戦闘操作の前）".into(),
            configured_ms: applied("timing.before_turn_ms", Some(t.before_turn_ms)),
            effective_ms: ms(t.before_turn_ms),
        },
        TimingRow {
            key: "before_cards_ms",
            label: "攻撃ボタン後（コマンドカード選択の前）".into(),
            configured_ms: applied("timing.before_cards_ms", Some(t.before_cards_ms)),
            effective_ms: ms(t.before_cards_ms),
        },
        TimingRow {
            key: "after_swap_ms",
            label: "オーダーチェンジの交代決定後".into(),
            configured_ms: applied("timing.after_swap_ms", Some(t.after_swap_ms)),
            effective_ms: ms(t.after_swap_ms),
        },
        TimingRow {
            key: "servant_details_wait_ms",
            label: "サーヴァント詳細を開いた後".into(),
            configured_ms: applied(
                "timing.servant_details_wait_ms",
                Some(t.servant_details_wait_ms),
            ),
            effective_ms: ms(t.servant_details_wait_ms),
        },
        TimingRow {
            key: "skill_ms_master",
            label: format!("マスタースキル後{skill}"),
            configured_ms: applied("timing.skill_ms", t.skill_ms),
            effective_ms: ms(t.skill_ms.unwrap_or(MASTER_SKILL_MS)),
        },
        TimingRow {
            key: "skill_ms_servant",
            label: format!("サーヴァントスキル後{skill}"),
            configured_ms: applied("timing.skill_ms", t.skill_ms),
            effective_ms: ms(t.skill_ms.unwrap_or(servant_skill_ms(fragment.mirrored))),
        },
        TimingRow {
            key: "tap_ms",
            label: "タップ後の追加待機".into(),
            configured_ms: applied(
                "timing.gestures.tap_ms",
                Some(t.gestures.milliseconds(false)),
            ),
            effective_ms: ms(t.gestures.milliseconds(false)),
        },
        TimingRow {
            key: "swipe_ms",
            label: "スワイプ後の追加待機".into(),
            configured_ms: applied(
                "timing.gestures.swipe_ms",
                Some(t.gestures.milliseconds(true)),
            ),
            effective_ms: ms(t.gestures.milliseconds(true)),
        },
    ];
    if t.raid_turn_delay_secs > 0 {
        // A real-time delay: the engine does not scale it by wait_percent.
        let delay = u32::from(t.raid_turn_delay_secs) * 1000;
        rows.push(TimingRow {
            key: "raid_turn_delay_secs",
            label: "レイドの各ターン開始前の追加待機（倍率を掛けない実時間）".into(),
            configured_ms: Some(delay),
            effective_ms: delay,
        });
    }
    TimingReport {
        wait_percent: t.wait_percent,
        rows,
    }
}

fn recording(fragment: &Fragment) -> Recording {
    let window = fragment.record_window.unwrap_or(RecordWindow::First);
    let [width, height] = SIZE;
    let per_second = 1000 / FRAME_MS;
    let clip_secs = MAX_FRAMES * usize::from(FRAME_MS) / 1000;
    let sampling = format!("ゲーム領域を{width}×{height}に縮めて毎秒最大{per_second}枚");
    let mut summary = match (fragment.record_screen, fragment.record_scope, window) {
        (false, ..) => "画面を録画しません。".to_owned(),
        (true, RecordScope::Run, _) => format!(
            "サポート選択から結果まで、識別できた画面を{sampling}記録します。{clip_secs}秒ごとに .local/recordings/screen-<開始時刻>-<分>-*.apng（APNG）を書き出し、最大{RUN_FILES}ファイルで終えます。"
        ),
        (true, RecordScope::Battle, window) => {
            let kept = match window {
                RecordWindow::First => format!("最初に確認した画像から最大{clip_secs}秒"),
                RecordWindow::Latest => format!("停止・終了直前の最大{clip_secs}秒"),
            };
            format!(
                "戦闘・コマンドカード・スキル演出の画面を続けて確認できたときだけ、{sampling}記録し、{kept}を残します。周回の終了・停止時に .local/recordings/screen-*.apng（音声なしのAPNG）として保存し、Safari などAPNG対応のビューアで再生できます。確認できた画像がなければファイルを作りません。"
            )
        }
    };
    if fragment.diagnostic_frames > 0 {
        let _ = write!(
            summary,
            "診断画像を最大{}枚 .local/diagnostics/ に保存します。",
            fragment.diagnostic_frames
        );
    }
    Recording {
        enabled: fragment.record_screen,
        scope: match fragment.record_scope {
            RecordScope::Battle => "battle",
            RecordScope::Run => "run",
        },
        window: match window {
            RecordWindow::First => "first",
            RecordWindow::Latest => "latest",
        },
        diagnostic_frames: fragment.diagnostic_frames,
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{self, Quest};
    use serde_json::{Value, json};
    use std::{fs, path::Path};

    const KEYS: [&str; 5] = [
        "minimum",
        "mlb",
        "stage_counter",
        "np_card_type",
        "np_card_detection",
    ];
    // The engine's own default for each reported target, in table order.
    const DEFAULTS: [&[f64]; 5] = [
        &[0.98, 0.85],
        &[0.70],
        &[
            0.985, 0.975, 0.965, 0.985, 0.972, 0.93, 0.85, 0.94, 0.98, 0.95, 0.90, 0.85,
        ],
        &[0.95, 0.97],
        &[0.86, 0.94],
    ];

    fn request(json: Value) -> Value {
        serde_json::from_str(&run(json.to_string().as_bytes()).unwrap()).unwrap()
    }

    fn quest(yaml: &str) -> Quest {
        config::parse(&format!(
            "version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {{}}\n{yaml}turns: [{{wave: 1, actions: []}}]\n"
        ))
        .unwrap()
    }

    fn defaults() -> Value {
        json!({
            "similarity": {"minimum": null, "mlb": null, "stage_counter": null, "np_card_type": null, "np_card_detection": null},
            "timing": {"wait_percent": 100, "skill_ms": null, "before_turn_ms": 450, "before_cards_ms": 1600,
                       "after_swap_ms": 450, "servant_details_wait_ms": 500, "tap_ms": 0, "swipe_ms": 0,
                       "raid_turn_delay_secs": 0},
            "game_area": null,
            "record_screen": false,
            "base_yaml": null
        })
    }

    fn with(mut value: Value, pointer: &str, field: Value) -> Value {
        *value.pointer_mut(pointer).unwrap() = field;
        value
    }

    fn percent(fraction: f64) -> f64 {
        (fraction * 1000.0).round() / 10.0
    }

    fn engine_similarity(q: &Quest, key: &str, default: f64) -> f64 {
        let s = q.similarity;
        percent(match key {
            "minimum" => s.minimum(default),
            "mlb" => s.mlb(default),
            "stage_counter" => s.stage_counter(default),
            "np_card_type" => s.np_card_type(default),
            "np_card_detection" => s.np_card_detection(default),
            _ => unreachable!("{key}"),
        })
    }

    fn row<'a>(report: &'a Value, key: &str) -> Option<&'a Value> {
        report["timing"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["key"] == key)
    }

    /// Parse the generated fragment as a quest and compare every reported value
    /// with what the engine reads from that quest.
    fn assert_engine_agrees(report: &Value) -> Quest {
        assert_eq!(report["rejections"], json!([]), "{report}");
        let q = quest(report["yaml"].as_str().unwrap());
        let rows = report["similarity"].as_array().unwrap();
        assert_eq!(rows.len(), 5);
        for ((row, key), defaults) in rows.iter().zip(KEYS).zip(DEFAULTS) {
            assert_eq!(row["key"], key);
            let targets = row["targets"].as_array().unwrap();
            assert_eq!(targets.len(), defaults.len(), "{key}");
            for (target, default) in targets.iter().zip(defaults) {
                assert_eq!(target["default_percent"], percent(*default), "{key}");
                assert_eq!(
                    target["effective_percent"],
                    engine_similarity(&q, key, *default),
                    "{key}"
                );
            }
        }
        assert_effect_matches_the_engine(rows, &q);
        assert_eq!(report["np_color_check"], q.similarity.checks_np_type());
        let t = q.timing;
        let ms = |value: u16| u64::try_from(t.scaled(value).as_millis()).unwrap();
        assert_eq!(report["timing"]["wait_percent"], t.wait_percent);
        for (key, effective) in [
            ("before_turn_ms", ms(t.before_turn_ms)),
            ("before_cards_ms", ms(t.before_cards_ms)),
            ("after_swap_ms", ms(t.after_swap_ms)),
            ("servant_details_wait_ms", ms(t.servant_details_wait_ms)),
            ("skill_ms_master", ms(t.skill_ms.unwrap_or(2300))),
            ("skill_ms_servant", ms(t.skill_ms.unwrap_or(100))),
            ("tap_ms", ms(t.gestures.milliseconds(false))),
            ("swipe_ms", ms(t.gestures.milliseconds(true))),
        ] {
            let row = row(report, key).unwrap_or_else(|| panic!("{key}"));
            assert_eq!(row["effective_ms"], effective, "{key}");
            assert!(!row["label"].as_str().unwrap().is_empty());
        }
        match row(report, "raid_turn_delay_secs") {
            Some(row) => assert_eq!(
                row["effective_ms"],
                u32::from(t.raid_turn_delay_secs) * 1000
            ),
            None => assert_eq!(t.raid_turn_delay_secs, 0),
        }
        q
    }

    /// A set key's effect counts the checks that a quest without that key,
    /// parsed by the engine, would run lower. `minimum` raises every check.
    fn assert_effect_matches_the_engine(rows: &[Value], q: &Quest) {
        let configured = q.similarity.configured();
        for (index, (row, key)) in rows.iter().zip(KEYS).enumerate() {
            assert_eq!(row["configured"], json!(configured[index]), "{key}");
            if configured[index].is_none() {
                assert_eq!(row["effect"], "default", "{key}");
                continue;
            }
            let others = KEYS
                .iter()
                .zip(configured)
                .enumerate()
                .filter(|&(other, _)| other != index)
                .filter_map(|(_, (key, value))| Some(format!("{key}: {}", value?)))
                .collect::<Vec<_>>();
            let removed = quest(&format!("similarity: {{{}}}\n", others.join(", ")));
            let counted = if index == 0 { 0..5 } else { index..index + 1 };
            let checks = counted
                .flat_map(|i| DEFAULTS[i].iter().map(move |default| (KEYS[i], *default)))
                .collect::<Vec<_>>();
            let lowered = checks
                .iter()
                .filter(|(key, default)| {
                    engine_similarity(q, key, *default) > engine_similarity(&removed, key, *default)
                })
                .count();
            let expected = match lowered {
                0 => "none",
                n if n == checks.len() => "all",
                _ => "partial",
            };
            assert_eq!(row["effect"], expected, "{key}");
        }
    }

    fn raised_labels(report: &Value) -> Vec<&str> {
        all_targets(report)
            .filter(|t| t["effective_percent"].as_f64() > t["default_percent"].as_f64())
            .map(|t| t["label"].as_str().unwrap())
            .collect()
    }

    fn effects(report: &Value) -> Vec<&str> {
        report["similarity"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["effect"].as_str().unwrap())
            .collect()
    }

    fn all_targets(report: &Value) -> impl Iterator<Item = &Value> {
        report["similarity"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|row| row["targets"].as_array().unwrap())
    }

    #[test]
    fn minimum_maximum_and_default_requests_report_what_the_engine_parses() {
        let report = request(defaults());
        assert_eq!(report["yaml"], "");
        assert_engine_agrees(&report);
        assert_eq!(effects(&report), ["default"; 5]);
        for row in report["similarity"].as_array().unwrap() {
            assert_eq!(row["configured"], Value::Null);
        }
        for target in all_targets(&report) {
            assert_eq!(target["effective_percent"], target["default_percent"]);
        }
        assert_eq!(row(&report, "before_turn_ms").unwrap()["effective_ms"], 450);
        assert_eq!(
            row(&report, "skill_ms_master").unwrap()["configured_ms"],
            Value::Null
        );
        assert_eq!(
            row(&report, "skill_ms_master").unwrap()["effective_ms"],
            2300
        );
        assert_eq!(
            row(&report, "skill_ms_servant").unwrap()["effective_ms"],
            100
        );

        let lowest = json!({
            "similarity": {"minimum": 50, "mlb": 50, "stage_counter": 50, "np_card_type": 50, "np_card_detection": 50},
            "timing": {"wait_percent": 50, "skill_ms": 0, "before_turn_ms": 0, "before_cards_ms": 0,
                       "after_swap_ms": 0, "servant_details_wait_ms": 0, "tap_ms": 0, "swipe_ms": 0,
                       "raid_turn_delay_secs": 0},
            "game_area": null,
            "record_screen": false,
            "base_yaml": null
        });
        let report = request(lowest);
        let q = assert_engine_agrees(&report);
        assert_eq!(effects(&report), ["none"; 5]);
        for row in report["similarity"].as_array().unwrap() {
            assert_eq!(row["configured"], 50);
        }
        for target in all_targets(&report) {
            assert_eq!(target["effective_percent"], target["default_percent"]);
        }
        assert_eq!(q.timing.wait_percent, 50);
        assert_eq!(q.timing.skill_ms, Some(0));
        assert_eq!(
            row(&report, "skill_ms_servant").unwrap()["configured_ms"],
            0
        );
        assert_eq!(row(&report, "skill_ms_servant").unwrap()["effective_ms"], 0);
        assert!(row(&report, "raid_turn_delay_secs").is_none());

        let highest = json!({
            "similarity": {"minimum": 100, "mlb": 100, "stage_counter": 100, "np_card_type": 100, "np_card_detection": 100},
            "timing": {"wait_percent": 300, "skill_ms": 5000, "before_turn_ms": 5000, "before_cards_ms": 5000,
                       "after_swap_ms": 5000, "servant_details_wait_ms": 5000, "tap_ms": 5000, "swipe_ms": 5000,
                       "raid_turn_delay_secs": 60},
            "game_area": null,
            "record_screen": false,
            "base_yaml": null
        });
        let report = request(highest);
        let q = assert_engine_agrees(&report);
        // `minimum` alone raises the support and CE checks. Every other check
        // is raised to 100% by both its own key and `minimum`, so removing
        // any one of those keys lowers nothing.
        assert_eq!(
            effects(&report),
            ["partial", "none", "none", "none", "none"]
        );
        for target in all_targets(&report) {
            assert_eq!(target["effective_percent"], 100.0);
        }
        assert_eq!(q.timing.wait_percent, 300);
        for key in [
            "before_turn_ms",
            "before_cards_ms",
            "after_swap_ms",
            "servant_details_wait_ms",
            "skill_ms_master",
            "skill_ms_servant",
            "tap_ms",
            "swipe_ms",
        ] {
            let row = row(&report, key).unwrap();
            assert_eq!(row["configured_ms"], 5000, "{key}");
            assert_eq!(row["effective_ms"], 15000, "{key}");
        }
        let raid = row(&report, "raid_turn_delay_secs").unwrap();
        assert_eq!(raid["configured_ms"], 60000);
        assert_eq!(raid["effective_ms"], 60000);
    }

    #[test]
    fn partial_effect_counts_only_targets_the_setting_raises() {
        let report = request(with(defaults(), "/similarity/stage_counter", json!(95)));
        assert_engine_agrees(&report);
        assert_eq!(
            effects(&report),
            ["default", "default", "partial", "default", "default"]
        );
        assert_eq!(report["similarity"][2]["configured"], 95);
        assert_eq!(report["yaml"], "similarity:\n  stage_counter: 95\n");
    }

    #[test]
    fn effect_compares_with_the_setting_removed() {
        // The minimum floor raises only the MLB mark (70%) at 80%.
        let report = request(with(defaults(), "/similarity/minimum", json!(80)));
        assert_engine_agrees(&report);
        assert_eq!(
            effects(&report),
            ["partial", "default", "default", "default", "default"]
        );
        assert_eq!(raised_labels(&report), ["礼装の最大解放マーク"]);

        // mlb 50 is below both its default and the minimum floor.
        let both = with(
            with(defaults(), "/similarity/minimum", json!(90)),
            "/similarity/mlb",
            json!(50),
        );
        let report = request(both);
        assert_engine_agrees(&report);
        assert_eq!(
            effects(&report),
            ["partial", "none", "default", "default", "default"]
        );
        assert_eq!(
            raised_labels(&report),
            [
                "通常・報酬礼装の識別",
                "礼装の最大解放マーク",
                "演出中のターン数字",
                "数字が読めない戦闘のWave表示の追跡",
                "ミラーリングの宝具"
            ]
        );

        let report = request(with(defaults(), "/similarity/minimum", json!(100)));
        assert_engine_agrees(&report);
        assert_eq!(
            effects(&report),
            ["all", "default", "default", "default", "default"]
        );
    }

    #[test]
    fn out_of_range_values_are_rejected_and_left_out_of_the_yaml() {
        let kept = with(
            with(defaults(), "/similarity/mlb", json!(90)),
            "/timing/after_swap_ms",
            json!(600),
        );
        for (pointer, value, field, key) in [
            ("/similarity/minimum", 0, "similarity.minimum", "minimum:"),
            ("/similarity/minimum", 101, "similarity.minimum", "minimum:"),
            (
                "/similarity/np_card_type",
                256,
                "similarity.np_card_type",
                "np_card_type:",
            ),
            (
                "/timing/wait_percent",
                24,
                "timing.wait_percent",
                "wait_percent:",
            ),
            (
                "/timing/wait_percent",
                301,
                "timing.wait_percent",
                "wait_percent:",
            ),
            (
                "/timing/before_turn_ms",
                5001,
                "timing.before_turn_ms",
                "before_turn_ms:",
            ),
            ("/timing/skill_ms", 65536, "timing.skill_ms", "skill_ms:"),
            ("/timing/tap_ms", -1, "timing.gestures.tap_ms", "tap_ms:"),
            (
                "/timing/swipe_ms",
                5001,
                "timing.gestures.swipe_ms",
                "swipe_ms:",
            ),
            (
                "/timing/raid_turn_delay_secs",
                61,
                "timing.raid_turn_delay_secs",
                "raid_turn_delay_secs:",
            ),
        ] {
            let report = request(with(kept.clone(), pointer, json!(value)));
            let rejections = report["rejections"].as_array().unwrap();
            assert_eq!(rejections.len(), 1, "{pointer} {value}: {report}");
            assert_eq!(rejections[0]["field"], field);
            assert!(!rejections[0]["message"].as_str().unwrap().is_empty());
            let yaml = report["yaml"].as_str().unwrap();
            assert!(!yaml.contains(key), "{pointer} {value}: {yaml}");
            assert!(yaml.contains("  mlb: 90\n"), "{yaml}");
            assert!(yaml.contains("  after_swap_ms: 600\n"), "{yaml}");
            let q = quest(yaml);
            assert_eq!(q.timing.after_swap_ms, 600);
            assert_eq!(q.similarity.mlb(0.70), 0.90);
        }
    }

    #[test]
    fn malformed_or_unknown_input_is_an_error() {
        assert!(run(&b"{"[..]).is_err());
        let mut unknown = defaults();
        unknown["timing"]["card_ms"] = json!(100);
        assert!(run(unknown.to_string().as_bytes()).is_err());
        let mut unknown = defaults();
        unknown["debug"] = json!(true);
        assert!(run(unknown.to_string().as_bytes()).is_err());
    }

    #[test]
    fn np_card_type_enables_the_color_check() {
        let report = request(with(defaults(), "/similarity/np_card_type", json!(71)));
        let q = assert_engine_agrees(&report);
        assert_eq!(report["np_color_check"], true);
        assert!(q.similarity.checks_np_type());
        assert_eq!(report["similarity"][3]["key"], "np_card_type");
        assert_eq!(report["similarity"][3]["effect"], "none");

        let report = request(defaults());
        assert_eq!(report["np_color_check"], false);
        assert!(
            !quest(report["yaml"].as_str().unwrap())
                .similarity
                .checks_np_type()
        );
    }

    #[test]
    fn custom_game_area_needs_a_valid_base_canvas() {
        let margins =
            |l: i64, t: i64, r: i64, b: i64| json!({"left": l, "top": t, "right": r, "bottom": b});
        let custom = |base: Value, area: Value| {
            request(with(
                with(defaults(), "/base_yaml", base),
                "/game_area",
                area,
            ))
        };
        let flow = "mirror_canvas: {window: [1024, 512], crop: [0, 0, 868, 440]}\n";
        for (base, area) in [
            (Value::Null, margins(76, 32, 80, 40)),
            (json!("quest: q\nparty: p\n"), margins(76, 32, 80, 40)),
            (json!(flow), margins(600, 0, 424, 0)),
            (json!(flow), margins(1000, 0, 100, 0)),
            (json!(flow), margins(0, 0, 0, 100)),
            (json!(flow), margins(-1, 32, 80, 40)),
        ] {
            let report = custom(base.clone(), area.clone());
            let rejections = report["rejections"].as_array().unwrap();
            assert_eq!(rejections.len(), 1, "{base} {area}: {report}");
            assert_eq!(rejections[0]["field"], "game_area");
            assert!(!report["yaml"].as_str().unwrap().contains("mirror_canvas"));
            assert_eq!(report["game_area"]["source"], "rejected");
        }

        let block =
            "quest: q\nmirror_canvas:\n  window:\n  - 1024\n  - 512\n  crop: [76, 32, 868, 440]\n";
        for base in [flow, block] {
            let report = custom(json!(base), margins(76, 32, 80, 40));
            let q = assert_engine_agrees(&report);
            assert_eq!(
                report["yaml"],
                "mirror_canvas: {window: [1024, 512], crop: [76, 32, 868, 440]}\n"
            );
            let canvas = q.mirror_canvas.unwrap();
            assert_eq!(
                (canvas.window, canvas.crop),
                ([1024, 512], [76, 32, 868, 440])
            );
            assert_eq!(
                report["game_area"],
                json!({"source": "custom", "window": [1024, 512], "crop": [76, 32, 868, 440], "margins": [76, 32, 80, 40]})
            );
        }

        // Inheriting a base canvas that `fgo check` would refuse is rejected, too.
        for base in [
            "mirror_canvas: {window: [1024, 512], crop: [0, 0, 1024, 412]}\n",
            "mirror_canvas: {window: [1024, 512]}\n",
            "[1, 2]",
        ] {
            let report = custom(json!(base), Value::Null);
            let rejections = report["rejections"].as_array().unwrap();
            assert_eq!(rejections.len(), 1, "{base}: {report}");
            assert_eq!(rejections[0]["field"], "game_area");
            assert!(!report["yaml"].as_str().unwrap().contains("mirror_canvas"));
            assert_eq!(report["game_area"]["source"], "rejected");
        }

        let report = custom(json!(block), Value::Null);
        assert_eq!(report["rejections"], json!([]));
        assert!(!report["yaml"].as_str().unwrap().contains("mirror_canvas"));
        assert_eq!(
            report["game_area"],
            json!({"source": "base", "window": [1024, 512], "crop": [76, 32, 868, 440], "margins": [76, 32, 80, 40]})
        );
        let report = request(defaults());
        assert_eq!(
            report["game_area"],
            json!({"source": "none", "window": null, "crop": null, "margins": null})
        );
    }

    #[test]
    fn recording_summary_follows_the_engine_constants() {
        let report = request(defaults());
        assert_eq!(report["recording"]["enabled"], false);
        assert!(!report["yaml"].as_str().unwrap().contains("record_screen"));

        let report = request(with(defaults(), "/record_screen", json!(true)));
        let yaml = report["yaml"].as_str().unwrap();
        assert!(yaml.contains("record_screen: true\n"), "{yaml}");
        let q = assert_engine_agrees(&report);
        assert!(q.record_screen);
        assert!(q.record_window.is_none() && q.diagnostic_frames == 0);
        let recording = &report["recording"];
        assert_eq!(recording["enabled"], true);
        assert_eq!(recording["scope"], "battle");
        assert_eq!(recording["window"], "first");
        assert_eq!(recording["diagnostic_frames"], 0);
        let summary = recording["summary"].as_str().unwrap();
        for part in [
            "320×180",
            "毎秒最大4枚",
            "60秒",
            ".local/recordings/screen-",
            "APNG",
        ] {
            assert!(summary.contains(part), "{part}: {summary}");
        }

        // The monitor never asks for these, but a quest that has them is described.
        for (yaml, scope, window, part) in [
            (
                "record_screen: true\nrecord_window: latest\n",
                "battle",
                "latest",
                "直前の最大60秒",
            ),
            (
                "record_screen: true\nrecord_scope: run\n",
                "run",
                "first",
                "最大60ファイル",
            ),
            (
                "diagnostic_frames: 5\n",
                "battle",
                "first",
                "診断画像を最大5枚",
            ),
        ] {
            let fragment: Fragment = serde_yaml_ng::from_str(yaml).unwrap();
            let described = serde_json::to_value(super::recording(&fragment)).unwrap();
            assert_eq!(described["scope"], scope);
            assert_eq!(described["window"], window);
            let summary = described["summary"].as_str().unwrap();
            assert!(summary.contains(part), "{part}: {summary}");
        }
    }

    #[test]
    fn reported_defaults_match_the_engine_call_sites() {
        for ((key, targets), defaults) in SIMILARITY.iter().zip(DEFAULTS) {
            let table = targets.iter().map(|(_, d)| *d).collect::<Vec<_>>();
            assert_eq!(table, defaults, "{key}");
        }
        assert_eq!(SIMILARITY.map(|(key, _)| key), KEYS);
        assert_eq!((MASTER_SKILL_MS, servant_skill_ms(true)), (2300, 100));
        assert_eq!(servant_skill_ms(false), 450);
        assert_eq!(crate::native_vision::STAGE_SAME, 0.85);

        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        for (file, literal, count) in [
            (
                "src/native_vision/support.rs",
                "const MIN_SIMILARITY: f64 = 0.98;",
                1,
            ),
            (
                "src/native_vision/support.rs",
                "similarity.minimum(MIN_SIMILARITY)",
                2,
            ),
            ("src/native_vision/rows.rs", "similarity.minimum(0.85)", 1),
            ("src/native_vision/rows.rs", "similarity.mlb(0.70)", 1),
            ("src/native_vision/mod.rs", "threshold: 0.985,", 2),
            (
                "src/native_vision/mod.rs",
                "thresholds.map(|n| similarity.stage_counter(n))",
                1,
            ),
            ("src/native_vision/combat.rs", "[0.965, 0.975]", 2),
            (
                "src/native_vision/combat.rs",
                "[0.972, super::WAVE.threshold]",
                1,
            ),
            (
                "src/native_vision/mod.rs",
                "similarity.stage_counter(anchor.threshold)",
                1,
            ),
            (
                "src/native_vision/animation.rs",
                "\"wave\", 39, [145, 155], 0.93",
                1,
            ),
            (
                "src/native_vision/animation.rs",
                "\"turn\", 76, [145, 135], 0.85",
                1,
            ),
            (
                "src/native_vision/animation.rs",
                "similarity.stage_counter(threshold)",
                1,
            ),
            (
                "src/native_vision/animation.rs",
                "similarity.stage_counter(0.94)",
                1,
            ),
            (
                "src/native_vision/animation.rs",
                "similarity.stage_counter(0.98)",
                1,
            ),
            (
                "src/native_vision/controls.rs",
                "similarity.stage_counter(0.95)",
                1,
            ),
            (
                "src/native_vision/controls.rs",
                "similarity.stage_counter(0.90)",
                1,
            ),
            (
                "src/native_vision/cards.rs",
                "similarity.np_card_type(0.95)",
                1,
            ),
            (
                "src/native_vision/cards.rs",
                "similarity.np_card_detection(0.86)",
                2,
            ),
            (
                "src/native_vision/details.rs",
                "similarity.np_card_type(0.97)",
                1,
            ),
            (
                "src/native_vision/layout.rs",
                "similarity.np_card_detection(0.94)",
                1,
            ),
            (
                "src/battle/stage.rs",
                "similarity.stage_counter(crate::native_vision::STAGE_SAME)",
                1,
            ),
            ("src/session.rs", "timing.skill_ms.unwrap_or(2300)", 1),
            (
                "src/session.rs",
                ".unwrap_or(if r.q.mirrored { 100 } else { 450 })",
                1,
            ),
        ] {
            let text = fs::read_to_string(root.join(file)).unwrap();
            assert_eq!(text.matches(literal).count(), count, "{file}: {literal}");
        }

        fn sources(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    sources(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let mut files = Vec::new();
        sources(&root.join("src"), &mut files);
        let skipped = [
            root.join("src/config.rs"),
            root.join("src/session/fine_tune.rs"),
        ];
        let calls: usize = files
            .iter()
            .filter(|path| !skipped.contains(*path))
            .map(|path| {
                let text = fs::read_to_string(path).unwrap();
                KEYS.iter()
                    .map(|key| text.matches(&format!("similarity.{key}(")).count())
                    .sum::<usize>()
            })
            .sum();
        assert_eq!(calls, 17);
    }
}
