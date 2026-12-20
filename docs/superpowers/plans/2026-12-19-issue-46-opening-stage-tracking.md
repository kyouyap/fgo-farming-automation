# Issue #46 初回Wave・ターンの追跡と安全な戦闘開始 実装計画

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 数字の閾値を変えずに、確認済みの新規出撃の直後から Wave・ターンを追跡して戦闘を開始・継続し、読めないときは入力せずに区別した理由で止める。

**Architecture:** 認識は数字が下限に届かない戦闘画面を `battle_unread` として、Wave 表示の柔らかい写し（`StageCounter`）を添えて返す。`battle::next` が出撃の記録・カード3枚・写しの変化・2枚一致から Wave・ターンを当てはめ、以後の処理は既存の `battle` と同じ経路を通す。送信直前の照合は生の画面同士で行う。ウインドウ特定は終了コードを分け、非表示・候補なしだけ入力保留で待つ。

**Tech Stack:** Rust 1.95.0、Swift（`scripts/window.swift`、SwiftUI なし）、Python 3.12（`.venv`、`tests/data/offline_mcp.py`）、固定版Mashの日本版保存画像。

**Spec:** `docs/superpowers/specs/2026-12-19-issue-46-opening-stage-tracking-design.md`

## Global Constraints

- 数字照合の閾値（0.985 など）と `similarity` の既定値を変えない。
- 実機への入力、`--ignored` 付きテスト、`fgo run` の実機実行はしない。
- 台帳の schema と Event を変えない。回復予算・出撃確認・聖晶石/令呪の承認の処理を変えない。
- 追加・変更した Rust の行は rustfmt 準拠。`cargo fmt` で全体を整形しない（base の既存差分20 hunk を残す）。
- 個人の端末画像・登録画像を使わない。固定版Mashの保存画像からテスト内で合成する。生成画像を commit しない。
- `cargo test` は `caffeinate -d -u` 付きで実行する。
- 新しいテストは本番コードに一時的な変異を入れて失敗することを確かめ、変異は元に戻す。

## Review Focus

- 出撃直後の当てはめが、この実行の出撃記録（`arm_opening`）なしには成立しないこと（再開・引継ぎ・画像だけの実行で入力0回）。
- 当てはめた写しが送信直前の照合を弱めないこと（`guard` は生の画面同士、`StageCounter` の等価は「同じ」の判定）。
- 数字の候補競合は従来どおり `unknown` のままであること。
- 待機中の `last == screen` による無限待機が起きないこと（`battle_unread` を除外）。
- ウインドウの待機は入力を保留し、復帰後に新しい画像で照合し直すこと。候補が複数なら待たないこと。

---

### Task 1: 認識 — `battle_unread` と Wave 表示の写し

**Files:**
- Create: `src/native_vision/stage.rs`（`StageCounter` の作成と比較）
- Create: `src/native_vision/opening_fixture.rs`（`#[cfg(test)]`、固定版Mashの画像からミラー画面と手本を合成）
- Modify: `src/native_vision/combat.rs`、`src/native_vision/mod.rs`、`src/vision.rs`

**Interfaces:**
- Produces: `pub struct StageCounter`（`compare(&self, &Self, same: f64) -> StageChange`、`PartialEq` は既定の「同じ」）、`pub enum StageChange { Same, Changed, Unclear }`、`Observation::stage: Option<StageCounter>`、画面ラベル `"battle_unread"`

- [ ] Step 1: 合成画像の補助を書く（`wave_1_of_3.png` を 697×392 に縮小して x=119 に置いた 868×440 RGB、手本 `preview-hud/attack/wave-1/turn-1/master`、`ready-1..9`、Wave・ターンの数字領域にだけぼかしを加えた実行時画面、2倍画面、数字の「1」を「3」に替えた Wave 表示）。
- [ ] Step 2: 失敗するテストを書く：実行時画面で数字が下限未満（`Recognizer::number` が `None`）、旧版では `unknown`。新版の期待は `battle_unread`、`ready` が読める、`wave`・`turn` は `None`、写しがある。等倍と Retina で観測が一致（geometry 以外）。「1/3」と「3/3」の写しは `Changed`、同じ画面の明るさ違いは `Same`、真っ暗な領域は `Unclear`。数字が2つ一致する画面は `unknown` のまま。
- [ ] Step 3: `StageCounter` と `combat::observe` を実装し、テストを通す。
- [ ] Step 4: 変異（`battle_unread` を `unknown` に戻す、比較の閾値を逆にする）で失敗を確認して戻す。
- [ ] Step 5: commit `feat(vision): read an operable battle whose stage digits stay below the template floor`

### Task 2: 戦況の同定 — `battle::stage`

**Files:**
- Create: `src/battle/stage.rs`
- Modify: `src/battle.rs`
- Test: `tests/battle.rs`

**Interfaces:**
- Consumes: Task 1 の `StageCounter`、`StageChange`、`"battle_unread"`
- Produces: `Battle::arm_opening(after: u64)`、`Battle::attributed(id) -> Option<(u8, u32)>`、`Battle::unread_reason() -> Option<&'static str>`、`Battle::awaiting_opening() -> bool`

- [ ] Step 1: 失敗するテスト：出撃の記録なしでは待機、記録ありでは2枚目で Wave 1・ターン1 の最初のスキル、1枚目は待機、使用済みスキルありは停止、読めた数字が Wave 2 なら停止、3ターン同じ Wave（写し同じ）、Wave 1→2→3（写しが変わる、Wave ごとのスキル）、写しが不明なら待機、写しなしなら待機、ターン途中は写しが同じなら続行、数字が読めるターンと読めないターンの混在。
- [ ] Step 2: 実装（先頭で当てはめ、写しで以後の処理を行う。ターン確定時に基準の写しを更新）。
- [ ] Step 3: 変異で失敗を確認して戻す。
- [ ] Step 4: commit `feat(battle): track the stage after a verified departure when digits are unread`

### Task 3: Runner・周回ループ・再開

**Files:**
- Modify: `src/runner.rs`、`src/session.rs`
- Test: `src/session.rs`（再生テスト）、`src/runner.rs`（単体）

- [ ] Step 1: 失敗するテスト：
  - 再生：サポート選択→出撃（`Start`）→`battle_unread` の合成画像→最初のスキル1回。等倍と Retina で同じ座標。出撃数1。
  - 出撃を記録していない実行（再開で `Playing` にしない、サポート選択の段階）で `battle_unread` は入力0回、タイムアウトで `[BATTLE_STAGE_UNREAD]`。
  - `--turn-one` 相当（`resume_turn_one`、`recover_turn_one`）と引継ぎが `battle_unread` で `[BATTLE_STAGE_UNREAD]` を返し、台帳を変えない。
  - 同じ画面ラベルでの待機に陥らない（2回目のスキルへ進む）。
- [ ] Step 2: 実装（`arm_opening` の呼び出し、経路、`EnterBattle`、目印待ち、タイムアウトの理由、ターン開始待機、`inspect` の表示、再開の理由）。
- [ ] Step 3: 変異で失敗を確認して戻す。
- [ ] Step 4: commit `fix(runner): start a verified departure on an unread battle and keep resume strict`

### Task 4: ウインドウ特定の理由分けと有限の待機

**Files:**
- Modify: `scripts/window.swift`、`src/mirror.rs`、`tests/data/offline_mcp.py`、`tests/cli.rs`

- [ ] Step 1: 失敗するテスト：`wait_for_window` が非表示を約10秒まで待ってから `[MIRROR_WINDOW_HIDDEN]`、途中で戻れば待ったことを返す、候補複数は即 `[MIRROR_WINDOW_AMBIGUOUS]`。`offline_mcp.py` に `hidden`（2回目のタップ前の status から非表示が続く → タップ1回で停止）、`hidden-recovered`（2回だけ非表示 → 新しい画像で照合し直して2回目のタップ）、`ambiguous`（即停止、タップ1回）。
- [ ] Step 2: 実装（終了コード、`Probe`、待機上限、文面）。`swiftc` で `window.swift` を型検査（成果物は scratchpad、`.local` を上書きしない）。
- [ ] Step 3: 変異で失敗を確認して戻す。
- [ ] Step 4: commit `fix(mirror): tell a hidden, missing or ambiguous mirroring window apart`

### Task 5: 文書

**Files:**
- Modify: `docs/verification.md`、`README.md`

- [ ] Step 1: `docs/verification.md` に #46 の節（保存画像の再生、模擬MCP、実機未検証を分ける）。README の「実機で実行する」「倒しきれなかった場合」に出撃直後の扱いと停止理由を短く追記。
- [ ] Step 2: commit `docs(verification): record the #46 replay, mock and unverified scope`

### 最終検証

- [ ] `git status --porcelain` が空であることを確認し、HEAD に対して1回だけ実行：`caffeinate -d -u cargo test --locked`、`uv run --frozen pytest vision/tests`、`cargo fmt --check`（既存20 hunk のみ）、`cargo clippy --all-targets -- -D warnings`、`git diff --check 167eea8..HEAD`、`swiftc` で `scripts/window.swift` の型検査。
