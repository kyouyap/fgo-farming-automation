# Issue #25 Fine-Tune 実効値の区別 実装計画

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fine-Tune・録画・デバッグの設定について、画面表示・生成YAML・エンジンの判定値を一致させ、一致させられない値は無効化または拒否する。

**Architecture:** Rust に `fgo fga-fine-tune`（stdin JSON → YAML断片と実効値の報告）を追加し、断片をエンジンの型で読み直した値から報告を作る。Swift は prefs を移行して要求を組み、コンパイル時は断片を埋め込み、設定画面は報告を表示する。デバッグ表示は既存の farm-status の認識範囲をオーバーレイに渡す。

**Tech Stack:** Rust 1.95（serde, serde_yaml_ng, serde_json, anyhow）、Swift 5 モード（/usr/bin/swiftc、SwiftUI/AppKit）、シェル

**Spec:** `docs/superpowers/specs/2026-12-19-issue-25-fine-tune-effective-values-design.md`（各タスクの前に必ず読む。区分・JSON形式・既定値・移行規則の正本）

## Global Constraints

- 作業は `/Users/takuya.ogata/orca/fgo-farming-automation/.worktrees/issue-25-fine-tune-effective-values` 内だけで行う。cargo の前に `export PATH="/opt/homebrew/opt/rustup/bin:$PATH" &&` を付ける。
- `cargo fmt`（全体整形）を実行しない。base には `cargo fmt --check` の既存差分20 hunk（src/mirror.rs, src/native_vision/animation.rs, src/native_vision/live.rs, src/runner.rs, src/session.rs）がある。追加・変更した行は rustfmt 準拠にし、`cargo fmt --check 2>&1 | grep '^Diff in'` に新しい hunk を増やさない（必要なら `rustfmt --edition 2024 --check <新規ファイル>` で個別確認）。
- 編集禁止: `src/mirror.rs`、`src/native_vision/**`、`tests/mirror.rs`（兄弟 #33 の担当）。読むのは可。
- `rm` でファイルを削除しない。push・PR作成・実機テスト（`--ignored`）・`fgo run` をしない。`.local/` をコミットしない。
- この環境の /usr/bin/swiftc には SwiftUI のマクロプラグインがなく、`@State` を使うファイルはコンパイルできない（base でも `tests/monitor_offline.sh` は TemplateEditor で失敗する）。新しい SwiftUI コードでは `@State` を使わず、`@StateObject`／`@ObservedObject`／`ObservableObject` を使う。
- 文言は日本語。区分ラベルは spec 4.1節の「実行に効く／効果なし／互換保存のみ／OS置換／非対応／表示のみ」をそのまま使う。
- コミットメッセージはリポジトリの形式（`feat(monitor): ...` など）で、本文末尾に次の2行を付ける:
  ```
  Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>
  Claude-Session: https://claude.ai/code/session_018Uj54DrBfWDXTY6icNHizz
  ```
- FGA の Swift ハーネスは `/private/tmp/claude-501/s/651031161388/scratchpad/fga_harness.sh <worktree>` で実行できる（`tests/monitor_offline.sh` と同じフラグで FgaStore・FgaSkillCommand・FgaYamlCompiler・FgaLootSettings・FgaStoppedRecovery・FgaOverlayLogic と、存在すれば FgaFineTune を実行。`FGA_EXTRA_SOURCES` で追加ソースを渡せる）。事前に `cargo build --locked --bins` が必要。

## Review Focus

1. 旧 prefs.json（`contract` なし）に一部キーが欠けている、または型が違う → 欠けたキーだけ既定値で補い、他の設定（周回設定一覧など）を失わない。Task 2 の `legacyPrefsKeepEffectiveValues` で欠落キーも検査する。
2. ベースYAMLの `mirror_canvas` がブロック形式（`window:\n  - 1024` など）で書かれている → Rust の serde で読むので自動・カスタムとも扱える。Task 1 の `custom_game_area_needs_a_valid_base_canvas` にブロック形式を1件含める。
3. カスタム余白でウインドウより大きい左右の和（`L + R >= W`）→ 減算でパニックせず拒否する。Task 1 の同テストに含める。
4. `fgo` バイナリが無い・アダプタが失敗する → 設定画面はどの行も「有効」と表示せず「実効値を確認できません」。コンパイルは `.gated`。Task 2 の `missingBinaryShowsNothingAsEffective` で検査する。
5. デバッグ表示ON で認識範囲が古い（4秒超）・別の実行のもの → 枠を出さない（既存の `FarmRecognitionDisplay.current` を使う）。Task 3 で `FgaDebugBox.boxes` に空入力を渡すと空配列になることを検査し、鮮度判定は既存関数に任せる。

---

### Task 1: Rust `fgo fga-fine-tune` と録画の生成関数

**Files:**
- Create: `src/session/fine_tune.rs`
- Modify: `src/session.rs`（`mod fine_tune;`、`Command::FgaFineTune`、実行分岐、周回開始時の録画生成を `recording::opted_in` 呼び出しに置換）
- Modify: `src/config.rs`（`Timing::validate` を `pub(crate)`、`Similarity::configured`）
- Modify: `src/session/recording.rs`（`opted_in`）
- Modify: `src/session/recording/screen.rs`（定数 `SIZE`・`FRAME_MS`・`MAX_FRAMES`・`RUN_FILES` を `pub(crate)`）
- Create: `tests/fine_tune.rs`

**Interfaces:**
- Produces (CLI): `fgo fga-fine-tune` は stdin の JSON（spec 4.2節の入力）を読み、stdout に spec 4.2節の出力 JSON を1つ書いて終了コード0。入力が JSON として不正、または未知キーがあれば非0とエラー文。範囲外の値は終了コード0のまま `rejections` に入る。
- Produces (JSON field names, Task 2 がそのままデコードする):
  - top: `yaml: String`, `rejections: [{field: String, message: String}]`, `similarity: [SimilarityRow]`, `np_color_check: bool`, `timing: {wait_percent: u16, rows: [TimingRow]}`, `game_area: {source: "custom"|"base"|"none"|"rejected", window: [u32;2]|null, crop: [u32;4]|null, margins: [u32;4]|null}`, `recording: {enabled: bool, scope: "battle"|"run", window: "first"|"latest", diagnostic_frames: u8, summary: String}`
  - `SimilarityRow`: `key: "minimum"|"mlb"|"stage_counter"|"np_card_type"|"np_card_detection"`, `configured: u8|null`, `effect: "default"|"none"|"partial"|"all"`, `targets: [{label: String, default_percent: f64, effective_percent: f64}]`（百分率、小数1桁）
  - `TimingRow`: `key: "before_turn_ms"|"before_cards_ms"|"after_swap_ms"|"servant_details_wait_ms"|"skill_ms_master"|"skill_ms_servant"|"tap_ms"|"swipe_ms"|"raid_turn_delay_secs"`, `label: String`, `configured_ms: u32|null`, `effective_ms: u32`（`raid_turn_delay_secs` の行は値>0のときだけ、`effective_ms` は秒×1000で倍率を掛けない）
  - `rejections[].field` は `similarity.minimum` などのYAMLパス、ゲーム領域は `game_area`。
- Produces (Rust): `pub(crate) fn run(input: impl std::io::Read) -> anyhow::Result<String>`（`fine_tune.rs`、JSON文字列を返す）、`pub(crate) fn opted_in(q: &crate::config::Quest, root: &Path) -> (Option<Recorder>, Option<screen::ScreenMovie>)`（`recording.rs`）、`pub(crate) fn configured(self) -> [Option<u8>; 5]`（`Similarity`、順序は minimum, mlb, stage_counter, np_card_type, np_card_detection）

- [ ] **Step 1: 単体テストを書く（`src/session/fine_tune.rs` の `#[cfg(test)] mod tests`）**

  補助: `fn request(json: serde_json::Value) -> serde_json::Value`（`run` を呼んで出力をパース）、`fn quest(yaml: &str) -> crate::config::Quest`（`"version: 1\nquest: q\nparty: p\nruns: 1\nmirrored: true\nsupport: {}\n"` + `yaml` + `"turns: [{wave: 1, actions: []}]\n"` を `config::parse`）。既定の要求は spec 4.2節の入力例。

  - `minimum_maximum_and_default_requests_report_what_the_engine_parses`: 3ケース。既定（全類似度 null、待機はエンジン既定、game_area null、record false）→ `yaml == ""`、全 `effect == "default"`、`targets` の `effective_percent == default_percent`。最低（類似度すべて50、wait_percent 50、待機すべて0、skill_ms 0）と最高（類似度すべて100、wait_percent 300、待機すべて5000、skill_ms 5000、raid 60）→ `rejections` 空、`quest(yaml)` の `similarity.minimum(0.98)`、`mlb(0.70)`、`stage_counter(0.985)`、`np_card_type(0.95)`、`np_card_detection(0.86)` を百分率にした値が、報告の該当 `targets[].effective_percent` と一致（最高は全対象100.0、最低は全対象が既定のまま）。`quest(yaml).timing.scaled(...)` のミリ秒が各 `TimingRow.effective_ms` と一致（最高: before_turn_ms 15000 など）。最低の `effect` は類似度すべて `none`。
  - `out_of_range_values_are_rejected_and_left_out_of_the_yaml`: similarity.minimum 0 と 101、wait_percent 24 と 301、before_turn_ms 5001、tap_ms -1、raid_turn_delay_secs 61 をそれぞれ単独で要求 → 該当 `field` が `rejections` に1件、`yaml` にそのキーが無い、他の項目は出力される。
  - `np_card_type_enables_the_color_check`: np_card_type 71 → `np_color_check == true`、`quest(yaml).similarity.checks_np_type()` が真、`np_card_type` 行の `effect == "none"`（71 < 95/97）。null → 偽。
  - `custom_game_area_needs_a_valid_base_canvas`: base_yaml なし／`mirror_canvas` なし／`L + R >= W`／縦横比が崩れる余白（例 window [1024,512]、余白 0,0,0,100）→ `game_area` が `rejections` に入り `yaml` に `mirror_canvas` が無く `game_area.source == "rejected"`。有効（base `mirror_canvas: {window: [1024, 512], crop: [0, 0, 868, 440]}`、余白 76,32,80,40）→ `yaml` に `mirror_canvas: {window: [1024, 512], crop: [76, 32, 868, 440]}`、`source == "custom"`、`margins == [76,32,80,40]`。ブロック形式の base（`mirror_canvas:\n  window:\n  - 1024\n  - 512\n  crop: [76, 32, 868, 440]`）でも同じ。game_area null + 有効な base → `source == "base"`、`margins == [76,32,80,40]`、`yaml` に `mirror_canvas` 無し。
  - `recording_summary_follows_the_engine_constants`: record_screen false → `enabled == false`、`yaml` に `record_screen` 無し。true → `yaml` が `record_screen: true\n` を含み、`scope == "battle"`、`window == "first"`、`summary` が `"320×180"`、`"毎秒最大4枚"`、`"60秒"`、`".local/recordings/screen-"`、`"APNG"` を含む。
  - `reported_defaults_match_the_engine_call_sites`: `env!("CARGO_MANIFEST_DIR")` から実行時に読み、各組 (ファイル, 文字列, 回数) を照合する: (`src/native_vision/support.rs`, `const MIN_SIMILARITY: f64 = 0.98;`, 1), (同, `similarity.minimum(MIN_SIMILARITY)`, 2), (`src/native_vision/rows.rs`, `similarity.minimum(0.85)`, 1), (同, `similarity.mlb(0.70)`, 1), (`src/native_vision/mod.rs`, `threshold: 0.985,`, 2), (同, `similarity.stage_counter(anchor.threshold)`, 1), (`src/native_vision/animation.rs`, `"wave", 39, [145, 155], 0.93`, 1), (同, `"turn", 76, [145, 135], 0.85`, 1), (同, `similarity.stage_counter(threshold)`, 1), (同, `similarity.stage_counter(0.94)`, 1), (同, `similarity.stage_counter(0.98)`, 1), (`src/native_vision/controls.rs`, `similarity.stage_counter(0.95)`, 1), (同, `similarity.stage_counter(0.90)`, 1), (`src/native_vision/cards.rs`, `similarity.np_card_type(0.95)`, 1), (同, `similarity.np_card_detection(0.86)`, 2), (`src/native_vision/details.rs`, `similarity.np_card_type(0.97)`, 1), (`src/native_vision/layout.rs`, `similarity.np_card_detection(0.94)`, 1), (`src/session.rs`, `timing.skill_ms.unwrap_or(2300)`, 1), (同, `.unwrap_or(if r.q.mirrored { 100 } else { 450 })`, 1)。さらに `src/` 配下の全 `.rs`（`config.rs` と `session/fine_tune.rs` を除く）で `similarity.minimum(`・`similarity.mlb(`・`similarity.stage_counter(`・`similarity.np_card_type(`・`similarity.np_card_detection(` の出現総数が 15 であること。

- [ ] **Step 2: `src/session/recording.rs` の単体テストを書く**

  - `opted_in_creates_nothing_when_disabled`: `record_screen` も `diagnostic_frames` も無い周回 → `(None, None)`、一時ディレクトリが空のまま。
  - `enabled_battle_recording_writes_nothing_without_confirmed_frames`: `record_screen: true` → `screen` が `Some`、`diagnostics` は `None`。何も観測せず `finish(root)` → 空の Vec、一時ディレクトリにファイルが無い。`diagnostic_frames: 5` → `diagnostics` が `Some`。

- [ ] **Step 3: `cargo test --locked --lib fine_tune` と `cargo test --locked --lib recording` が失敗（未定義）することを確認**

- [ ] **Step 4: 実装する**

  - `config.rs`: `Timing::validate` を `pub(crate)`、`Similarity::configured`。
  - `fine_tune.rs`: 入力は `serde::Deserialize` + `deny_unknown_fields`、数値は `i64`。類似度の検証は `serde_yaml_ng::from_str::<Similarity>(&format!("{key}: {value}"))`、待機は `Timing { 該当項目: u16::try_from(v)?, ..Timing::default() }.validate()`（u16 に入らない値も拒否）。断片の読み直しは未知キーを許す非公開構造体（spec 4.2節の項目をエンジンの型で持つ）。ベースYAMLは `struct { mirror_canvas: Option<MirrorCanvas> }` で読む（他キーは無視）。カスタム余白は checked 演算で crop を作り `MirrorCanvas::resolve(window)` で検証。録画の `summary` は `screen.rs` の定数から組み立てる。対象表と既定値は spec 4.2節。
  - `recording.rs`: `opted_in` を追加し、`session.rs` の周回開始時の `diagnostic_frames > 0` と `record_screen` の分岐をこの呼び出しに置き換える（`live.vision.capture_diagnostics = true` は `diagnostics` が `Some` のときだけ）。
  - `session.rs`: `mod fine_tune;` と `Command::FgaFineTune`（doc: `/// Compile monitor Fine-Tune settings from stdin JSON and report the engine's effective values`）。分岐は `FgaLootPolicy` と同形で `fine_tune::run(std::io::stdin().lock())?` を stdout へ。

- [ ] **Step 5: 単体テストが通ることを確認**

  Run: `cargo test --locked --lib fine_tune && cargo test --locked --lib recording`
  Expected: PASS

- [ ] **Step 6: 統合テスト `tests/fine_tune.rs` を書く**

  - `custom_margins_move_taps_by_left_and_top_only`: 余白 (L,T,R,B) = (0,0,0,0), (76,32,80,40), (0,0,156,72), (120,0,0,0), (0,60,0,0), (13,7,151,65)。各ケースで window = (L+868+R, T+440+B)、base_yaml = `mirror_canvas: {window: [W, H], crop: [0, 0, 868, 440]}`。`env!("CARGO_BIN_EXE_fgo")` の `fga-fine-tune` に既定の要求＋`game_area` を渡し、`rejections` が空で、`yaml` を周回YAMLに入れて `fgo::config::parse` した `q.mirror_canvas` を得る。scale 1 と 2 で、`Observation`（`tests/mirror.rs` 外の自前定義。`src/mirror.rs` の `calibrated_crop_maps_back_to_window_points_and_rejects_drift` と同じ JSON 形: screen `support`、`scroll_position` 200、`capture_origins` {skills 43, master 117, cards 86}、`rows` に `y: 0.4` の行1件）を作り、`geometry.points_size = [W, H]`、`pixels = [W*s, H*s]`、`rect = [(L+98)*s, (T+39)*s, 697*s, 392*s]`、`mirror_canvas = Some(canvas.resolve(pixels))`。余白なし（868×440、canvas なし）の同じ観測を基準に、`fgo::mirror::guard(&obs, &next, Intent::ScrollTop)` と `Intent::Pick(0)` の `arguments()` の x・y が基準＋(L, T) と一致する。
  - `swift_generated_canvas_taps_the_same_target`: 環境変数 `FGA_TEST_FINE_TUNE_YAML` があればそのファイル、なければ埋め込みの周回YAML（`mirror_canvas: {window: [1024, 512], crop: [76, 32, 868, 440]}` を含む）を `fgo::config::parse` し、crop の x・y を (L, T) として上と同じ照合を scale 1・2 で行う。

- [ ] **Step 7: 統合テストを実行**

  Run: `cargo test --locked --test fine_tune`
  Expected: PASS（2件）

- [ ] **Step 8: 整形と静的検査**

  Run: `rustfmt --edition 2024 --check src/session/fine_tune.rs tests/fine_tune.rs` と `cargo clippy --all-targets -- -D warnings`、`cargo fmt --check 2>&1 | grep '^Diff in'` が base の20件だけ。
  Expected: 新しい差分・警告なし

- [ ] **Step 9: Commit**

  ```bash
  git add src/session/fine_tune.rs src/session.rs src/config.rs src/session/recording.rs src/session/recording/screen.rs tests/fine_tune.rs
  git commit  # feat(fine-tune): report effective Fine-Tune values from the engine types
  ```

### Task 2: Swift の prefs 移行・アダプタ呼び出し・YAML生成

**Files:**
- Modify: `scripts/monitor/FgaModels.swift`（`FgaFineTunePrefs`）
- Create: `scripts/monitor/FgaFineTune.swift`
- Modify: `scripts/monitor/FgaYamlCompiler.swift`
- Modify: `scripts/monitor/install.sh`（コンパイル対象に `scripts/monitor/FgaFineTune.swift` を追加）
- Modify: `tests/monitor_offline.sh`（FgaFineTune ハーネスの追加、FgaYamlCompiler・FgaLootSettings のソースに `FgaFineTune.swift` を追加、非 native 部で `FGA_TEST_FINE_TUNE_YAML=... cargo test --offline --locked --test fine_tune`、件数表示の更新）
- Create: `tests/data/FgaFineTuneTest.swift`
- Modify: `tests/data/FgaStoreTest.swift`、`tests/data/FgaYamlCompilerTest.swift`、`tests/data/FgaLootSettingsTest.swift`（コンパイルが通るよう必要な範囲だけ）

**Interfaces:**
- Consumes: Task 1 の CLI と JSON フィールド名。
- Produces (Swift):
  - `FgaFineTunePrefs`: `minSimilarity`, `mlbSimilarity`, `stageCounterSimilarity`, `npCardTypeSimilarity`, `npCardDetectionSimilarity`, `skillDelay` を `Int?`（既定 nil）。`waitBeforeTurn` 450、`waitBeforeCards` 1600、`waitAfterOrderChange` 450、`clickWaitTime` 0、`swipeWaitTime` 0。`static let contractVersion = 2`。手書き `Codable`（キー `contract`）、移行規則は spec 4.4節。
  - `enum FgaFineTuneCategory: String { case effective, noEffect, compatOnly, osReplaced, unsupported, displayOnly }` と `var label: String`（"実行に効く" "効果なし" "互換保存のみ" "OS置換" "非対応" "表示のみ"）。
  - `struct FgaFineTuneRequest: Encodable, Equatable`（Task 1 の入力 JSON と同じキー）と `init(prefs: FgaPrefs, baseYamlText: String?, raidTurnDelaySecs: Int)`。カスタム領域のときだけ `game_area` を入れる。
  - `struct FgaFineTuneReport: Decodable, Equatable`（Task 1 の出力。`yaml`, `rejections`, `similarity`, `npColorCheck`, `timing`, `gameArea`, `recording`）。
  - `enum FgaFineTuneAdapter { static func run(_ request: FgaFineTuneRequest, fgoBinary: URL, workspaceRoot: URL) throws -> FgaFineTuneReport }`（`FgaYamlCompiler.runProcess` と同じ要領で stdin に JSON）。
  - `struct FgaFineTuneCaption: Equatable { let category: FgaFineTuneCategory; let text: String }` と、`extension FgaFineTuneReport` の `func similarityCaption(_ key: String) -> FgaFineTuneCaption`、`func timingCaption(_ key: String) -> FgaFineTuneCaption`（`skill_ms` は master/servant 2行をまとめる）、`func gameAreaCaption() -> FgaFineTuneCaption`、`func rejection(_ field: String) -> String?`、`var recordingCaption: FgaFineTuneCaption`。拒否された項目は `.unsupported`、`effect == "none"` は `.noEffect`、`"default"` は `.effective`（エンジン既定で動作中と表示）、それ以外は `.effective`。`text` に実効値（例 `"実効 98%（登録済みサポート画像）"`、`"450ms × 100% = 450ms"`）を入れる。
  - `enum FgaFineTuneSettings { static let fixed: [String: FgaFineTuneCaption] }`: `stageCounterNew`/`clickDelay`/`swipeMultiplier` → `.compatOnly`、`clickDuration`/`swipeDuration` → `.osReplaced`、`debugMode` → `.displayOnly`。各 `text` は spec 4.1節の理由。
  - `static let unavailableCaption = FgaFineTuneCaption(category: .unsupported, text: "実効値を確認できません（fgo を確認してください）")`。
  - `FgaCompileGateItem.Kind.fineTuneRejected`。

- [ ] **Step 1: 失敗するテストを書く**

  - `FgaStoreTest` に `legacyPrefsKeepEffectiveValues`: `contract` の無い旧 prefs.json（旧既定値 80/70/85/70/80、skillDelay 500、waitBeforeTurn 500、waitBeforeCards 2000、waitAfterOrderChange 1000、clickWaitTime 300、swipeWaitTime 700 と、旧既定でない値 minSimilarity 90・waitBeforeTurn 600 の2パターン。さらに `swipeDuration` キーを欠落させる）を書いて `loadPrefs` → 旧既定は nil／エンジン既定、旧既定でない値はそのまま、欠落キーは既定、`battleConfigList` などほかの設定は保持。保存し直すと `"contract" : 2` を含み、再読込で値が変わらない（新形式で 500 を明示保存した `waitBeforeTurn` が 450 に戻らない）。既存の往復テストは `Int?` に合わせて最小限直す。
  - 新規 `FgaFineTuneTest.swift`（引数: fgo バイナリ）: `minimumMaximumAndDefaultCaptions`（Task 1 Step 1 と同じ最低・最高・既定を prefs から作り `FgaFineTuneAdapter.run` → 最高の `similarityCaption("minimum")` が `.effective` で `"100%"` を含む、最低は `.noEffect`、既定は `.effective` で `"98%"` を含む。`timingCaption("before_turn_ms")` は最高で `"15000ms"` を含む）、`rejectedValuesAreNeverEffective`（wait 倍率 10 → `rejection("timing.wait_percent")` が非 nil、該当 caption が `.unsupported`）、`savedOnlyItemsAreNeverEffective`（`FgaFineTuneSettings.fixed` のどれも `.effective` でない）、`missingBinaryShowsNothingAsEffective`（存在しないパスで `run` が throw）。
  - `FgaYamlCompilerTest` に `fineTuneRoundTrip`: (a) 最高値の prefs でコンパイル → `.ready`、YAML がアダプタの `yaml` を部分文字列として含む。(b) wait 倍率 10 → `.gated` で `kind == .fineTuneRejected`。(c) カスタム領域＋ベースYAMLなし → `.gated`。(d) ベースYAML `mirror_canvas: {window: [1024, 512], crop: [0, 0, 868, 440]}`（`turns` 付き）＋カスタム余白 76,32,80,40 → `.ready`、YAML が `crop: [76, 32, 868, 440]` を含み、`crop: [0, 0, 868, 440]` を含まない。環境変数 `FGA_TEST_FINE_TUNE_YAML` があればこのYAMLを書き出す。(e) 自動領域＋同ベース → ベースのブロックを継承。(f) `recordScreen` false → `record_screen`・`record_window`・`record_scope`・`diagnostic_frames` を含まない。true → `record_screen: true` を1回だけ含む。(g) `npCardTypeSimilarity = 71` と、`.local/catalog.json` に編成を登録し手本フォルダに `np-*.png` が無いワークスペース → `.gated`（`fgoCheckFailed`、detail に `similarity.np_card_type`）。

- [ ] **Step 2: ハーネスが失敗することを確認**

  Run: `cargo build --locked --bins && FGA_EXTRA_SOURCES=scripts/monitor/FgaFineTune.swift /private/tmp/claude-501/s/651031161388/scratchpad/fga_harness.sh <worktree>`
  Expected: FAIL（未定義またはアサーション）

- [ ] **Step 3: 実装する**（Interfaces のとおり。`compileBattleYAML` は自前の similarity・timing・record_screen 出力を削除してアダプタの `yaml` を、旧 similarity・timing を出していた位置に埋め込む。`rejections` があれば `.gated`。カスタム領域のときは継承ループから `mirror_canvas` を外す）

- [ ] **Step 4: ハーネスが通ることを確認**

  Run: Step 2 と同じ（`FGA_KEEP_FINE_TUNE_YAML=/private/tmp/claude-501/s/651031161388/scratchpad/fine-tune.yaml` を付ける）と、`FGA_TEST_FINE_TUNE_YAML=/private/tmp/claude-501/s/651031161388/scratchpad/fine-tune.yaml cargo test --locked --test fine_tune`
  Expected: `FGA harnesses passed`、Rust 2件 PASS

- [ ] **Step 5: Commit**（`feat(monitor): compile Fine-Tune settings through the engine adapter`）

### Task 3: 設定画面の区分表示とデバッグ枠の接続、文書

**Files:**
- Modify: `scripts/monitor/FgaMoreOptionsView.swift`（`FgaMoreOptionsView`, `FgaFineTuneView`）
- Modify: `scripts/monitor/FgaFineTune.swift`（`final class FgaFineTunePreviewModel: ObservableObject`）
- Modify: `scripts/monitor/FgaOverlayController.swift`（`FgaDebugBox.boxes`、幅基準の描画）
- Modify: `scripts/monitor/FgaApp.swift`（`handleUpdatedSnapshot` でのデバッグ枠、`persistPrefs`／`stopService` でのクリア）
- Modify: `tests/data/FgaOverlayLogicTest.swift`
- Modify: `docs/epic2/similarity.md`, `docs/epic2/timing.md`, `docs/epic2/canvas.md`, `docs/epic2/diagnostic-frames.md`（GUIの扱いを各1段落）、`docs/epic2/settings-coverage.tsv`（gameOffset 4行・debugMode・recordScreen・skillDelay と類似度5行の evidence／remaining を実装に合わせる。status は既存の値域内）、`docs/epic2/decisions.tsv`（1行追加）

**Interfaces:**
- Consumes: Task 2 の `FgaFineTuneRequest`, `FgaFineTuneAdapter`, `FgaFineTuneReport` と caption 関数、`FgaFineTuneSettings.fixed`, `FgaFineTuneCategory.label`。
- Produces:
  - `final class FgaFineTunePreviewModel: ObservableObject { @Published private(set) var report: FgaFineTuneReport?; @Published private(set) var failed: Bool; func refresh(request: FgaFineTuneRequest, fgoBinary: URL, workspaceRoot: URL) }`（バックグラウンドで実行し、メインスレッドで最新の要求の結果だけを反映）。
  - `extension FgaDebugBox { static func boxes(pixelWidth: CGFloat, regions: [(id: String, label: String, rect: CGRect, matched: Bool?)]) -> [FgaDebugBox] }`。`normalizedRect` は各値を `pixelWidth` で割った値（幅基準）。`matched` が true は緑、false は赤、nil は青。`pixelWidth <= 0` または空入力は空配列。`FgaDebugOverlayView` は x・y・w・h すべてに `geo.size.width` を掛ける。

- [ ] **Step 1: `FgaOverlayLogicTest` に失敗するテストを書く**

  - `debugBoxesUseTheCaptureWidth`: pixelWidth 1736、領域 `("viewport", "ゲーム領域", CGRect(x: 196, y: 78, width: 1394, height: 784), nil)` → `normalizedRect == CGRect(x: 196/1736, y: 78/1736, width: 1394/1736, height: 784/1736)`、色は青。matched true/false で緑/赤。空配列・pixelWidth 0 → 空。
  - `debugModeOffHidesThePanel`: `debugMode = false` で `setDebugBoxes` に1件渡しても、パネルを表示しない状態（既存の `syncDebugPanel` の条件を、テストから観測できる `var isShowingDebugPanel: Bool` で公開して検査）。

- [ ] **Step 2: 失敗を確認**（`fga_harness.sh`）

- [ ] **Step 3: 実装する**

  - `FgaFineTuneView`: `@StateObject private var preview = FgaFineTunePreviewModel()`。`.onAppear` と `.onChange(of: coordinator.prefs.fineTune)` で `refresh`（ベースYAMLは `coordinator.selectedBattleConfigForCurrentServer()?.macBinding?.baseYamlPath` を読む。fgo は `coordinator.workspaceRoot/target/debug/fgo`）。類似度5項目と `skillDelay` は「上書き」トグル＋ステッパー（OFF→nil、ON→既存値か FGA 値 80/70/85/70/80・500 で開始）。各行の下に区分ラベルと caption。互換保存のみ・OS置換の行は `.disabled(true)`。ゲーム領域は報告の `gameArea`（window・crop・余白4値）を表示し、`source` が base/custom 以外でカスタム余白の入力を `.disabled`、「現在のキャリブレーションから読み込む」ボタンで `margins` を4値へ書き込む。拒否理由は赤字。`preview.failed` または report nil のときは `unavailableCaption`。
  - `FgaMoreOptionsView`: `recordScreen` の下に `recordingCaption.text`（同じ preview モデルを `@StateObject` で持つ）、`debugMode` の下に `FgaFineTuneSettings.fixed["debugMode"]`。Fine-Tune 導線の要約で nil は「既定」。
  - `FgaApp.handleUpdatedSnapshot`: `FarmRecognitionDisplay.current(snap, for: selection)` が `.visible(area, _)` かつ `prefs.debugMode` なら `area.regions`（id は `kind.rawValue`、label は `kind.title`、matched nil）と `area.checks`（label は `role.title`、matched）から `FgaDebugBox.boxes(pixelWidth: area.pixels.width, ...)`、それ以外は空配列を `overlay.setDebugBoxes` に渡す。`persistPrefs` で `debugMode` が偽になったら空配列を渡す。
  - SwiftUI の型検査: この環境ではアプリ全体をコンパイルできないため、スクラッチに最小のスタブ（`FgaAppCoordinator` の使用メンバー、`FgaRoute`、`SupportImages.open` など、ビューが参照する型だけ）を書き、`/usr/bin/swiftc -swift-version 5 -warnings-as-errors -typecheck scripts/monitor/{FgaModels,FgaStore,FgaSkillCommand,FgaYamlCompiler,FgaFineTune,FgaMoreOptionsView}.swift <stub>.swift` を通す。スタブはコミットしない。`FgaApp.swift` と `FgaOverlayController.swift` の変更は同様にスタブで型検査するか、変更を最小にして差分で確認する。

- [ ] **Step 4: 確認**

  Run: `FGA_EXTRA_SOURCES=scripts/monitor/FgaFineTune.swift /private/tmp/claude-501/s/651031161388/scratchpad/fga_harness.sh <worktree>`、スタブでの型検査、`uv run --frozen python scripts/check_settings_coverage.py`、`uv run --frozen pytest scripts/test_check_settings_coverage.py`
  Expected: すべて成功

- [ ] **Step 5: Commit**（`feat(monitor): label Fine-Tune effects and show the debug recognition area`）
