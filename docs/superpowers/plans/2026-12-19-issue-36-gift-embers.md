# Issue #36 プレボ種火受取の内訳表示と上限反映 実装計画

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** プレボの種火受取で、承認前に受取予定・残り枠・対象外の行・上限の残りを示し、本家の上限入力を Mac 側の設定へ正しく反映するか、反映できない理由を開始前に示す。あわせて混在・並替・スクロール・上限・空き枠・行の変化・再起動を模擬検査で固定する。

**Architecture:** 判定と同じ `choose_gift` のループで内訳（`GiftReview`）を作り、`panel-action` のプレビューに `gift_review` として載せる。本家の上限は `panel-action --set-gift-limits` が YAML の構文木を書き換えて検証し、モニターはそれを呼ぶだけにする。Swift は SwiftUI を含まない `PanelResponse.swift` で読み取りと検証を行い、ビューは並べるだけ。

**Tech Stack:** Rust 1.95（serde、serde_yaml_ng、clap）、Python 3（模擬 MCP）、Swift 6（Foundation のみのテスト）

**Spec:** `docs/superpowers/specs/2026-12-19-issue-36-gift-embers-design.md`

## Global Constraints

- cargo を使うコマンドは `export PATH="/opt/homebrew/opt/rustup/bin:$PATH" &&` を先頭に付け、テストは `caffeinate -d -u cargo test ...` で実行する。
- `cargo fmt` を実行しない。追加・変更した行だけ rustfmt 準拠にし、`cargo fmt --check 2>&1 | grep '^Diff in'` が base の 20 hunk 以外を含まないことを確かめる。
- SwiftUI を含むファイル（`PanelWindow.swift`）は型検査できない。変更は表示だけにし、ロジックは `PanelResponse.swift` に置く。
- 承認値（`approve_once`・`approve_batch`）の計算に `gift_review` を含めない。
- `Usage` と台帳のスキーマは変えない。
- 文言は日本語。理由の文は `GiftBudget::check` の既存の文をそのまま使う。

## Review Focus

- 単一品目・チェック欄なしの一覧（`gift-list.yaml`）のプレビュー：従来どおり `gift` 画面を返し、`gift_review.planned` は 1 行。Task 1 の単体テストで固定する。
- 抽選の `on_full` から移った一覧：`limits`・`total` の `received` は `usage.received` を使う。Task 1 の単体テストで固定する。
- 選択途中（チェック済みの行がある）のプレビュー：`planned` はチェック済みの行を含む。Task 3 の選択途中の再開で固定する。
- フロー形式の `policy: {...}` への本家上限の反映：Task 2 と Task 5 のテストで固定する。
- `gift_review` を持たない応答（他のモード、従来の CLI）をモニターが受け付けること：Task 4 の既存テストがそのまま通ることで確かめる。

---

### Task 1: 受取の内訳と上限到達時の停止理由（Rust）

**Files:**
- Modify: `src/actions/gifts.rs`（`GiftReview` 型、`GiftBudget` の判定結果と残り）
- Modify: `src/actions.rs`（再エクスポート）
- Modify: `src/native_vision/panel/gifts.rs`（`Page` に `excluded`・`review`、判定ループの理由付け、停止理由）
- Modify: `src/native_vision/panel.rs`（`Reading::gift_review()`）
- Modify: `src/actions/operation.rs`（プレビューに `gift_review`）
- Test: `src/actions/tests.rs`

**Interfaces:**
- Produces:
  - `pub struct GiftReview { free_slots: u32, planned: Vec<GiftRow>, planned_total: u32, remaining_slots: u32, excluded: Vec<ExcludedGift>, unregistered: u32, limits: Vec<ItemBudget>, total: TotalBudget }`（`Serialize`、フィールドは pub）
  - `pub struct ExcludedGift { row, item: String, quantity: u32, reason: String }`
  - `pub struct ItemBudget { item: String, min_stack, max_stack, received, planned, max_total: u32 }`
  - `pub struct TotalBudget { received, planned, max_total: u32 }`
  - `GiftPlan::review(&self, free_slots: u32, received: u32, received_items: &BTreeMap<String,u32>, planned: &[GiftRow], excluded: Vec<ExcludedGift>, unregistered: u32) -> GiftReview`
  - `GiftBudget::shortage(&self) -> String`（受け取れない理由の要約。品目別・合計の受取数と空き枠）
  - `Reading::gift_review(&self) -> Option<&GiftReview>`
  - プレビュー JSON の最上位キー `gift_review`

- [ ] **Step 1: 失敗するテストを書く** `src/actions/tests.rs` に `gift_review_lists_planned_excluded_and_remaining`：混在方針（gold_xp min 2/max 4/total 6、silver_xp max 5/total 5、全体 12）、受取済み silver 2・合計 2 で、planned=[gold 3]、excluded=[fou 3 "受取対象が一致しません"]、free 9 の `review` が `planned_total 3`、`remaining_slots 6`、limits の gold `received 0 planned 3 max_total 6`、silver `received 2 planned 0 max_total 5`、total `received 2 planned 3 max_total 12` になること。単一品目（ember max_stack 5 total 10、received 5）では limits が 1 件で `received 5`。`gift_budget_shortage_names_each_limit`：gold 6/6・silver 5/5・合計 11/12・空き枠 9 の `shortage()` が `gold_xp 6/6`・`silver_xp 5/5`・`合計 11/12`・`空き枠 9` を含むこと。
- [ ] **Step 2: 失敗を確かめる** `caffeinate -d -u cargo test --locked --lib gift_review` → コンパイルエラー（未定義）。
- [ ] **Step 3: 実装** 型と `review`・`shortage` を `src/actions/gifts.rs` に追加。`choose_gift` の判定ループを `if planned.len() >= max_rows { Err("一度に受け取る行数の上限です") } else { budget.take(&gift) }` の形にして、失敗した行を `excluded` に積む（チェック済みなら従来どおり「条件外の受取行が選択されています」で止める）。末尾・空き枠 0 の判定の後、スクロールの前に `ensure!(budget.has_space(), "受け取れる残りの上限または空き枠がありません（{}）", budget.shortage())`。各 `return Ok(...)` の前に `page.review = Some(plan.review(...))`。`operation::step` の初回プレビューで `preview["gift_review"]` を設定。
- [ ] **Step 4: 通ることを確かめる** `caffeinate -d -u cargo test --locked --lib gift` と `caffeinate -d -u cargo test --locked --test action_frames resumed_frame gift_receipt` が通る。
- [ ] **Step 5: Commit** `feat(gifts): show planned, excluded and remaining gift budgets before approval`

### Task 2: 本家の上限入力を反映する `--set-gift-limits`（Rust）

**Files:**
- Modify: `src/actions/operation.rs`（`pub fn gift_limits(yaml: &Path, data: &[u8], update: &str) -> Result<serde_json::Value>`）
- Modify: `src/bin/panel-action.rs`（`--set-gift-limits JSON`、`--set-skill-goals` と同じ排他）
- Test: `tests/action_frames.rs`（`gift_limits_follow_fga_inputs_or_name_the_missing_setting`）

**Interfaces:**
- Consumes: `operation::validate`、`Task::parse`
- Produces: `Profile::gift_items(&self) -> BTreeSet<String>`（`src/native_vision/panel.rs`）。CLI `panel-action <yaml> --set-gift-limits '{"max_stack":N,"max_total":M,"gold_item":"gold_xp"}'`（標準入力に YAML）→ 標準出力 `{"yaml": String, "changed": bool, "item": String}`。JSON は `deny_unknown_fields`、`max_stack`・`max_total` は 1 以上、`gold_item` は任意。

- [ ] **Step 1: 失敗するテストを書く** 一時ディレクトリに `sample_png` で画像を作り、`gift-list.yaml`（フロー形式・単一品目）を入力に `{"max_stack":2,"max_total":100}` → 成功、`changed: true`、出力 YAML を `Task` として読むと `max_stack 2`・`max_total 100`、`--validate-stdin` も通る。同じ値（5/10）→ `changed: false`。混在（`items` に gold_xp と silver_xp、行の item の手本に両方）に `gold_item: gold_xp` → gold の規則だけ変わり、silver と全体の `max_total` は不変。`gold_item` なし・gold_xp の規則なし → 失敗し、標準エラーに `gold_xp`。gold_xp の規則はあるが行の手本にない → 失敗し「手本」を含む。`mode: lottery` → 失敗し `mode: gifts` を含む。`max_stack: 0` → 失敗。
- [ ] **Step 2: 失敗を確かめる** `caffeinate -d -u cargo test --locked --test action_frames gift_limits` → 未知の引数で失敗。
- [ ] **Step 3: 実装** `skill_editor` の書き換え部と同じ手順（`serde_yaml_ng::Value` を書き換え、`to_string`、往復一致、`validate`）。手本の確認は `Task::parse` 後の profile から `gift_list` の各行と `gift` 画面の `fields.item` の `Choices` の値を集めて判定する（`panel.rs` に `Profile::gift_items(&self) -> BTreeSet<String>` を追加）。
- [ ] **Step 4: 通ることを確かめる** 同じコマンドで PASS。
- [ ] **Step 5: Commit** `feat(panel-action): apply FGA gift limits through the YAML tree`

### Task 3: 混在一覧の模擬検査（受入条件）

**Files:**
- Modify: `tests/data/panel_mcp.py`（`exercise_gift_embers`、`gift-` 系の遷移、`only == "gift-embers"`）
- Modify: `tests/action_frames.rs`（`gift_embers_mixed_lists_stop_before_unapproved_or_out_of_range_rows`）

**Interfaces:**
- Consumes: Task 1 の `gift_review`、Task 1 の停止理由の文（「受け取れる残りの上限または空き枠がありません」）
- Produces: なし

- [ ] **Step 1: テストを書く** 方針 `{mode: gifts, select_gifts: true, max_gift_rows: 3, max_total: 12, max_scrolls: 1, items: [{item: gold_xp, min_stack: 2, max_stack: 4, max_total: 6}, {item: silver_xp, max_stack: 5, max_total: 5}]}`。行は 3 つ、各行の識別子・品目（gold_xp・silver_xp・fou）・個数・チェック欄を画像片で作る。検査する場面（すべてタップ座標を記録と照合）：
  1. 混在：[fou 3, gold 5, silver 2]・空き枠 9 → `gift_review.planned == [silver 2]`、excluded の理由が「受取対象が一致しません」「1行の受取個数が範囲外です」、`remaining_slots == 7`。連続承認で silver の行と受取ボタンだけをタップ。
  2. チェック済みの範囲外の行（gold 5 にチェック）→ プレビュー失敗、タップ 0。
  3. 承認前の変化：プレビュー後に行が入れ替わった画面で承認値を使う → 失敗、タップ 0。
  4. 並替：[gold 3, silver 3, gold 2] で連続承認 → 1 行目を選んだ後の画面で行が並び替わると `completed == 1` で終わり、タップは 1 回。並び替わった画面のプレビューは失敗。元の順に戻すと残りを選び、3 行の結果で確定し、品目別の合計が gold 5・silver 5。
  5. 応答消失と再起動：受取ボタンで応答が途切れる → 再実行は「結果未確認」、古い承認値の再利用も失敗、結果画面で `--check-result` が `sent: false` で確定、タップは増えない。
  6. 金銀の上限：gold 5/6・silver 5/5 の状態で [silver 1, gold 2] → silver は「品目別の累積上限」、gold も「品目別の累積上限」（残り 1 < 2）→ 「受け取れる残りの上限または空き枠がありません」でスクロールしない。
  7. 空き枠不足：空き枠 3 で [silver 2, gold 3] → planned は silver 2 だけ、gold は「受取の空き枠が不足しています」。空き枠 1 で [gold 2, gold 3] → 停止理由に「空き枠 1」。
  8. スクロール：受け取れる行がない頁 → `scroll_gifts` を承認、移動後の頁の行は別承認（連続承認は `completed == 1`）。
- [ ] **Step 2: 失敗を確かめる** Task 1 の変更を一時的に戻すか、期待する理由の文を変えると失敗することを確かめる（変異は戻す）。
- [ ] **Step 3: 通ることを確かめる** `caffeinate -d -u cargo test --locked --test action_frames gift_embers` が PASS。
- [ ] **Step 4: Commit** `test(gifts): cover mixed ember lists, reorder, limits and restart with the mock MCP`

### Task 4: モニターでの内訳表示（Swift）

**Files:**
- Modify: `scripts/monitor/PanelResponse.swift`（`PanelGiftReview`、`PanelOffer.giftReview`、検証）
- Modify: `scripts/monitor/PanelWindow.swift`（表示のみ）
- Test: `tests/data/PanelSessionTest.swift`（`mixed-gifts` に `gift_review`、不整合の `mixed-gifts-bad-review`）

**Interfaces:**
- Consumes: プレビュー JSON の `gift_review`（Task 1）
- Produces: `struct PanelGiftReview: Decodable, Equatable { fields: [PanelField] }`、`PanelOffer.giftReview: PanelGiftReview?`

- [ ] **Step 1: 失敗するテストを書く** `mixed-gifts`（連続承認）のプレビューに整合した `gift_review` を足し、`preview.offer.giftReview?.fields` に「受取後の空き枠」「対象外 r9」があること。`mixed-gifts-bad-review`（`remaining_slots` が合わない）はプレビュー失敗。
- [ ] **Step 2: 失敗を確かめる** `swiftc ... PanelResponse.swift PanelSession.swift tests/data/PanelSessionTest.swift` がコンパイルエラー。
- [ ] **Step 3: 実装** 検証：`plannedTotal == Σplanned`、`plannedTotal <= freeSlots`、`remainingSlots == freeSlots - plannedTotal`、各行 `valid`、limits と total で `received + planned <= maxTotal`、`confirmation.giftPlan` が空でなければ `giftPlan == planned`。`PanelWindow` の受取候補の下に `ForEach(review.fields)` を置く。
- [ ] **Step 4: 通ることを確かめる** PanelSession テストが最後まで通る。
- [ ] **Step 5: Commit** `feat(monitor): show the gift review before approving a receipt`

### Task 5: 本家の上限入力のゲート（Swift）

**Files:**
- Modify: `scripts/monitor/FgaYamlCompiler.swift`（プレボ受取は `--set-gift-limits`、`--validate-stdin` にベース YAML のパス）
- Test: `tests/data/FgaYamlCompilerTest.swift`

**Interfaces:**
- Consumes: Task 2 の CLI
- Produces: なし（`FgaPanelCompileResult` の既存の形）

- [ ] **Step 1: 失敗するテストを書く** 一時ディレクトリにパネル画像と単一品目フロー形式の YAML を置き、`maxGoldEmberSetSize = 2`・`maxGoldEmberTotalCount = 100` で `.giftBox` を compile → `.ready(mintedNewJob: true)` で、書き出した YAML に `max_stack: 2`・`max_total: 100`。基礎の値と同じなら `mintedNewJob: false`。混在で gold_xp の規則がない YAML → `.gated` に `missingCalibrationBlock` と詳細に `gold_xp`。
- [ ] **Step 2: 失敗を確かめる** `cargo build --locked --bins` 後、`swiftc ... FgaModels FgaStore FgaSkillCommand FgaYamlCompiler + FgaYamlCompilerTest` を実行して失敗。
- [ ] **Step 3: 実装** `compilePanelYAML` でプレボ受取のときだけ `runProcess(panelActionBinary, arguments: [baseURL.path, "--set-gift-limits", json], cwd: baseDir, stdinData: resolved)` を呼び、出力 JSON の `yaml`・`changed` を使う。失敗時は `missingCalibrationBlock` のゲート（タイトル「本家の金種火の上限をベース YAML に反映できません」、詳細に CLI の理由）。`patchPanelYAML` の `.giftBox` の行置換を削除。
- [ ] **Step 4: 通ることを確かめる** 同じコマンドで最後まで通る。
- [ ] **Step 5: Commit** `fix(monitor): apply FGA gift limits through panel-action and gate what cannot be applied`

### Task 6: 文書

**Files:**
- Modify: `docs/epic2/gift-mixed-embers.md`、`docs/epic2/decisions.tsv`、`docs/verification.md`

- [ ] **Step 1:** 内訳表示、上限到達時の停止、本家上限の反映先（単一品目・`gold_xp`）、再起動時の扱い、模擬検査の範囲と実機未検証を追記。`decisions.tsv` に 1 行（受取の内訳を判定と同じ関数で作る／表示と判定の食い違いを防ぐ／`tests/data/panel_mcp.py`／結果）。
- [ ] **Step 2: Commit** `docs(gifts): record the gift review, FGA limits and mock coverage`
