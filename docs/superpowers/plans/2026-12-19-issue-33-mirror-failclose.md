# Issue #33 画面取得・倍率・切断時の入力防止の検証 実装計画

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 標準入力と高速入力で同じ fail-closed 条件を満たすことを、保存画像と模擬MCPのテストで固定する。

**Architecture:** 本番コードは変えない。既存の模擬MCP（`tests/data/offline_mcp.py`）に接続断・応答喪失の場面と高速版の起動を足し、標準と高速の比較を `tests/data/transport_parity.py` に置く。保存画像の再生（`tests/data/offline_replay.py`）と `tests/mirror.rs` で倍率の比較を足す。

**Tech Stack:** Rust 1.95.0（`cargo test`）、Python 3.12（`.venv`、OpenCV）、固定版Mashの日本版保存画像。

**Spec:** `docs/superpowers/specs/2026-12-19-issue-33-mirror-failclose-design.md`

## Global Constraints

- 実機への入力、`--ignored` 付きテスト、`fgo run` の実機実行はしない。
- `src/` を変えない。テストで欠陥が見つかった場合だけ、spec に記録してから修正する。
- 追加・変更した Rust の行は rustfmt 準拠。`cargo fmt` で全体を整形しない（base の既存差分20 hunk を残す）。
- 標準と高速の比較では、MCP要求の名前の列、タップ引数、停止の有無を完全一致で比べる。
- 個人の端末画像・登録画像を使わない。固定版Mashの保存画像と合成画像だけを使う。

## Review Focus

- 高速版の模擬サーバーが実際に起動されたか：起動したスタブが `transport` に `fast` を記録し、標準出力の「座標タップ 高速版」と合わせて Task 2 で確認する。
- 応答が届かないタップの後に、画像取得も再送もない：Task 2 の `lost` で最後の要求が `tap` であることを確認する。
- 接続断の status の後に画像取得がない：Task 2 の `disconnected` で最後の要求が `status` であることを確認する。
- 倍率の違う手本で誤って開始しない：Task 3 で等倍の編成手本をRetinaの再生に使い、`Pick(0)` の後に停止することを確認する。
- 環境変数 `FGO_STOCK_MIRROR` が残っていると高速版が選ばれない：Task 2 で子プロセスの環境から外す。

---

### Task 1: 補正済みミラーの操作座標を等倍と2倍で比べる

**Files:**
- Test: `tests/mirror.rs`

**Interfaces:**
- Consumes: `fgo::mirror::guard`、`fgo::vision::Observation`（JSONから生成）
- Produces: なし

- [ ] **Step 1: テストを書く**

`calibrated_mirror_selects_the_same_window_point_at_one_x_and_retina`。868×440 pt のウインドウで、`pixels`・`rect`（98, 39, 697, 392）・`capture_origins`（43, 117, 86）を倍率1と2で掛けた観測値を作る。次の15操作で `guard(before, now, intent)` の `(method, arguments)` が倍率1と2で一致することを確かめる。

`ScrollTop`・`Scroll`（scroll_position 200）、`Refresh`（scroll_position 96、refresh_ready）、`Pick(0)`（y 0.47、fingerprint あり）、`Start`（party_ok）、`Skill(2, 3)`・`MasterMenu(true)`・`EnemyTarget(2)`・`Attack`（master_open false、enemies 1〜3、enemy_target 3）、`Card(1)`・`Np(1)`（nps [1]）、`Bond`（win）、`Exp`（exp_prompt）、`Loot`、`Repeat`。

- [ ] **Step 2: 実行する**

Run: `cargo test --locked --test mirror calibrated_mirror`
Expected: PASS（既存の動作の固定。変換は整数倍で厳密に一致する）

- [ ] **Step 3: 感度を確かめる**

2倍側の `cards` の原点を2画素ずらすと `Card(1)` で失敗することを一時的に確かめ、元に戻す。

- [ ] **Step 4: Commit**

```bash
git add tests/mirror.rs
git commit -m "test(mirror): compare calibrated taps at 1x and Retina"
```

### Task 2: 模擬MCPに接続断・応答喪失を加え、標準と高速を比べる

**Files:**
- Modify: `tests/data/offline_mcp.py`
- Create: `tests/data/transport_parity.py`
- Test: `tests/cli.rs`

**Interfaces:**
- Produces: `offline_mcp.exercise(binary, case, monitor=None, fast=False) -> tuple[list[str], list[str], bool] | None`（MCP要求名の列、タップ引数のJSON行、CLIが失敗したか。`readonly` と早期に返す場面は `None`）
- Produces: `transport_parity.compare_transports(exercise, binary, case) -> None`
- Produces: `offline_mcp.py <fgo> parity-<case> <farm-status>` で比較を実行する

- [ ] **Step 1: テストを書く**

`tests/cli.rs` に追加する。

- `disconnect_at_the_final_status_blocks_a_prepared_tap`：`offline_bridge("disconnected")`
- `lost_tap_reply_is_never_resent`：`offline_bridge("lost")`
- `fast_transport_keeps_every_fail_closed_check`：`scale`、`moved`、`changed-dialog`、`recovered`、`disconnected`、`lost` について `offline_bridge("parity-<case>")`

- [ ] **Step 2: 実行して失敗を確かめる**

Run: `cargo test --locked --test cli -- disconnect_at lost_tap fast_transport`
Expected: FAIL（模擬サーバーが `disconnected`・`lost`・`parity-` を知らない）

- [ ] **Step 3: 模擬サーバーと比較を実装する**

`offline_mcp.py`：
- `TRANSPORT_CASES = {"recovered", "moved", "changed-dialog", "disconnected", "lost"}`。サポート一覧から始まりタップ後に編成画面へ移る場面。
- `server(case, transport="stock")` は起動時に `transport` ファイルへ自分の種別を追記する。
- `disconnected`：7回目以降の status を `Disconnected` にする（`moved` と同じ位置。2回目のタップの直前の最後の status）。
- タップごとに引数を `taps` へ1行のJSONで追記する。`lost` では追記後に応答せず終了する。
- `exercise(..., fast=True)` は同じスタブを `.local/mirroir-mcp-fast` にも置き、`server <case> fast` で起動させる。CLIの環境から `FGO_STOCK_MIRROR` を外す。
- 判定：`disconnected` はタップ1回・失敗・最後の要求が `status`・「ミラーリング未接続」。`lost` はタップ1回・最後の要求が `tap`・失敗。全場面で `transport` が期待どおりの1行で、標準出力に「座標タップ 標準版／高速版」。

`transport_parity.py`：`FAIL_CLOSED_CASES` に含まれる場面を標準と高速で1回ずつ実行し、両方が失敗し、戻り値が完全一致することを確かめる。

- [ ] **Step 4: 実行して成功を確かめる**

Run: `cargo test --locked --test cli -- disconnect_at lost_tap fast_transport changing_scale mission_control changed_dialog moving_the_window inspect_over cancel_during`
Expected: PASS

- [ ] **Step 5: 感度を確かめる**

`CheckedIntent::report_mode` を一時的に `if fast {` にすると、`parity-moved` が編成確認のタップ引数の差で失敗することを確かめ、元に戻す。

- [ ] **Step 6: Commit**

```bash
git add tests/data/offline_mcp.py tests/data/transport_parity.py tests/cli.rs
git commit -m "test(mirror): run fail-closed transport cases on the fast path"
```

### Task 2b（レビュー後の修正）: 応答喪失の記録継続と補正済みミラーの高速経路

**Files:**
- Modify: `tests/data/offline_mcp.py`、`tests/data/transport_parity.py`、`tests/cli.rs`

- [ ] **Step 1:** `lost` では tap を記録した後も stdin の要求を記録し続け、応答だけを返さない。判定に「タップ1回、最後の要求が `tap`、stderr に `timed out`」を使う。
- [ ] **Step 2:** `write_mirrored_list(prefix, fixture)` で合成した 868×440 の補正済みサポート一覧と手本を置く。`MIRRORED_CASES = {"mirrored-sent", "mirrored-moved", "mirrored-disconnected", "mirrored-changed"}`。4回目の status が最初のタップ直前の最終照合。`mirrored-sent` はタップ後の status を `Paused by the owner` にして止める。
- [ ] **Step 3:** `compare_transports` は要求の列を完全一致で比べ、定型タップの場面では高速側の各タップが標準側に `"fgo_skip_report": true` を加えたものと一致することを求める。`mirrored-sent` ではタップが1回あること。
- [ ] **Step 4:** `tests/cli.rs` の比較テストを `fast_transport_matches_standard_on_uncalibrated_taps`、`fast_transport_never_resends_a_lost_tap`、`fast_routine_taps_keep_the_final_check_on_a_calibrated_mirror` に分ける。
- [ ] **Step 5: 感度を確かめる。** `send_guarded` の送信失敗時に再送を入れると `lost_tap_reply_is_never_resent` が、高速版の定型タップで照合を省くと `fast_routine_taps_keep_the_final_check_on_a_calibrated_mirror` が失敗することを確かめ、元に戻す。
- [ ] **Step 6:** 画面スリープで止まらないよう `caffeinate -d -u cargo test --locked --test cli` で全場面（gui-* を含む）を通す。

### Task 3: 周回8操作をRetinaでも再生する

**Files:**
- Modify: `tests/data/offline_replay.py`

- [ ] **Step 1: テストを書く**

等倍の8操作（`Pick(0)`〜`Pick(0)`）の直後に、同じ保存画像を原寸（2560×1440、1280×720 pt）で各3枚並べて再生する。

- 等倍で登録した `party.png` のままなら、終了コードが非0、「画面・編成・進行が一致しません」、出力された操作は `["Pick(0)"]` だけ。
- `party.png` をRetinaの編成画像に差し替えると、成功し、出力が等倍の出力と完全一致する。
- 後続の検査のため `party.png` を等倍に戻す。

- [ ] **Step 2: 実行する**

Run: `cargo test --locked --test replay replay_cli`
Expected: PASS

- [ ] **Step 3: Commit**

```bash
git add tests/data/offline_replay.py
git commit -m "test(replay): replay the saved route at Retina"
```

### Task 4: 検証記録と設計資料

**Files:**
- Modify: `docs/verification.md`
- Create: spec と本計画

- [ ] **Step 1:** `docs/verification.md` に「画面取得・倍率・切断時の入力防止（#33）」の節を加える。既存の検証で満たしていた条件、追加したテスト、編成手本の倍率固定、画面スリープ中のモニターテスト、実機未検証の項目を書く。
- [ ] **Step 2: Commit**

```bash
git add docs/verification.md docs/superpowers/specs/2026-12-19-issue-33-mirror-failclose-design.md docs/superpowers/plans/2026-12-19-issue-33-mirror-failclose.md
git commit -m "docs(verification): record mirror fail-closed checks for #33"
```

### 最終検証

working tree が clean な HEAD で1回だけ実行する。

```sh
cargo test --locked
uv run --frozen pytest vision/tests
cargo fmt --check
cargo clippy --all-targets -- -D warnings
git diff --check c481cb1b127404582ae5bf13250ec58dd303187b..HEAD
```

`cargo fmt --check` は base の既存20 hunkだけで失敗し、新規差分が0であることを確認する。`cargo test --locked` は `caffeinate -d -u` を付けて実行する（画面スリープ中はモニターの一時停止ゲートが入力を止め、gui-* の場面が進まない）。
