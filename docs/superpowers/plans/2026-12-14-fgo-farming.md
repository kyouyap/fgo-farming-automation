# FGO自動周回 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 日本版FGOのサポート選択画面から、クエスト別YAMLの手順と消費上限に従って同じクエストを繰り返す。

**Architecture:** RustのCLIが周回状態と消費記録を持ち、Mash由来のPython子プロセスが画面を読む。Rustが決めた操作を1件ずつ検査し、mirroir-mcp経由でMac標準のiPhoneミラーリングに送る。保存画像の再生と実機で同じ判断処理を使う。

**Tech Stack:** Rust 1.95.0、Cargo、serde、serde_json、serde_yaml_ng、clap、rusqlite、Python 3.12.9、uv、OpenCV、RapidOCR 3.10.0、ONNX Runtime 1.24.4、MCP（stdio）。バージョンは試作環境を起点とした計画値。

**Spec:** [承認済み設計書](../specs/2026-12-14-fgo-farming-design.md)（承認対象 `989bf061c13c71bff4f303ee2283e5be68706dc9`）。実装前に両文書を読む。

## Global Constraints

- 本人のMacと普段のiPhoneを使用。接続、認証、クエスト選択、編成の用意は手動。Java、ADB、scrcpy、Tauriの起動は不要。
- [Mash](https://github.com/ZaiZheTingDun/mash-app) は `8a8ea31626ba65e88f23d1d7493f536c7bf524e8`、[mirroir-mcp](https://github.com/jfarcand/mirroir-mcp) は `065777deb497f4f2b2da018e0cb7ebfc30a34d47` に固定。上流の判定処理を優先し、大規模な書き直しが必要なら根拠と分離できなかった部分を報告して方式を再検討する。
- 使い捨て試作は破棄済み。製品用に再現する。実行時の通信はローカルのみ。個人の画像・モデル・ゲーム素材・実行記録はGit対象外。画像保存は既定で無効。
- YAMLはversion 1。周回数だけunlimited可。りんごは指定順、上限0・省略は使用禁止。聖晶石、令呪、コンティニュー、申請、売却、指定外の追撃・自動復帰は禁止。
- 不明時は入力しない。演出・ロードの待機は既定120秒。Ctrl+C以降に新規入力を送らない。実際のゲーム操作は設計承認の範囲外。規約上のアカウント制限リスクと実行範囲はTask 11で扱う。

## Review Focus

1. 確定直後にプロセスが落ちても同じりんごを再送せず、残数を増やさない（Task 7）。
2. サポート一覧のスクロール途中で別の行の礼装・名前・数字が混じったら選択しない（Task 4）。
3. 判断と入力の間に倍率、余白、表示対象が変わったら入力を破棄する（Task 9）。
4. 同じWaveが続いても演出中や同一フレームの再受信でターンを消費しない（Task 5）。
5. 同じ設定ファイル名でも中身や参照画像が変わったら以前の実行を再開しない（Task 7）。

---

## ファイル構成と進め方

現状はREADMEと設計文書だけ。以下は新規作成予定で、READMEの更新は最後に行う。実行時には専用の作業ブランチを使い、コマンドはリポジトリ直下で実行する。各タスクはテスト失敗を確認してから実装し、最後に記載したパスだけをコミットする。

| ファイル | 責務 |
| --- | --- |
| `src/main.rs`、`src/lib.rs`、`src/config.rs`、`src/catalog.rs` | コマンド、公開モジュール、YAML検査、ローカル登録情報 |
| `scripts/prepare.py`、`upstream.lock.json`、`THIRD_PARTY_NOTICES.md` | 固定版の取得・検証、利用条件、原本との差分 |
| `vision/worker.py`、`vision/support.py`、`vision/scenes.py`、`src/vision.rs` | Pythonのセッション、候補行と画面の認識、Rustとの通信 |
| `src/mash.rs`、`src/support.rs`、`src/battle.rs`、`src/recovery.rs` | 上流判定との接続、サポート探索、戦闘、AP回復 |
| `src/journal.rs`、`src/runner.rs` | 永続化・排他、状態遷移、操作候補の発行 |
| `src/mirror.rs`、`src/session.rs` | MCP通信と座標変換、実行制御・停止 |
| `tests/`、`vision/tests/`、`examples/quest.yaml` | RustとPythonの検証、設定例 |

Rustのクレート名は `fgo`。共通の `Result<T>` は `anyhow::Result<T>`、テストの同名関数は各テストファイルに置く。新規モジュールは該当タスクで `src/lib.rs` に公開する。自動テスト中は実機のMCPを起動しない。各タスクのテストにある短い補助関数名はそのテスト内で実装し、実際の公開関数を呼び出す。テスト側に製品の条件判定を複製しない。

### Task 1: YAMLを検査する最小CLI

**Files:** 作成 `Cargo.toml`、`Cargo.lock`、`rust-toolchain.toml`、`.gitignore`、`src/{main,lib,config}.rs`、`examples/quest.yaml`、`tests/config.rs`。

**Interfaces:** 入力は設計書のYAML例。出力は `config::parse(text: &str) -> Result<Quest>`。Questは設定の各キーを保持し、runsは `Runs::Count(u64) | Runs::Unlimited`、行動は `Action::Skill { servant: u8, slot: u8, target: Option<u8> } | Action::Np(u8)`。

- [ ] 設計書の例を転記し、Cargoの最小構成と失敗テストを作る。`example_defaults` で `assert_eq!(q.turns.len(), 3)`、`assert_eq!(q.support.min_skills, [Some(10),Some(10),Some(8)])`。同じWaveの複数行と空actionsを許す。`reject_invalid` で未知・重複キー、必須キー欠落、0周、負数、重複りんご、聖晶石、飛び番、追撃の位置違い、範囲外の番号、宝具重複・4枚、宝具後のスキル、色重複について `assert!(parse(&bad).is_err())`。
- [ ] `cargo test --test config` でparse未定義を確認する。
- [ ] Cargo.tomlで共通のanyhow、serde、serde_json、serde_yaml_ng、clap、sha2、base64を宣言する。main.rsは初期の構文検査を呼び、config.rsに厳密なデシリアライズと行・項目つきエラーを実装する。省略時は更新3回、Arts→Buster→Quick、追撃なし。必須項目はversion、quest、party、runs、support、turns。ローカル素材・記録用 `.local/`、`.venv/`、target等を除外する。
- [ ] `cargo test --test config` で全例成功を確認する。
- [ ] `git add -- Cargo.toml Cargo.lock rust-toolchain.toml .gitignore src/{main,lib,config}.rs examples/quest.yaml tests/config.rs && git commit -m "Parse and validate quest YAML" -- Cargo.toml Cargo.lock rust-toolchain.toml .gitignore src/{main,lib,config}.rs examples/quest.yaml tests/config.rs`

### Task 2: 依存物と手本をローカルで解決する

**Files:** 作成 `scripts/prepare.py`、`upstream.lock.json`、`THIRD_PARTY_NOTICES.md`、`pyproject.toml`、`uv.lock`、`src/catalog.rs`、`tests/catalog.rs`、`vision/tests/test_prepare.py`。変更 `src/{main,lib}.rs`。

**Interfaces:** `parse(text: &str) -> Result<Quest>` を使用。`catalog::resolve(q: &Quest, root: &Path) -> Result<Catalog>` は日本版の名前→宝具名、礼装名→ID、編成名→画像、照合用データのSHA-256を返す。`scripts/prepare.py --offline` は取得せず検査する。

- [ ] `test_wrong_sha` で `assert verify(fake_tree, wrong_sha) is False`、`check_is_local` で `assert_eq!(device_calls, 0)`、`assert!(resolve(&q, &missing).is_err())`。成功時は周回数と赤銅10・黄金2の順序を標準出力で検査する。
- [ ] `cargo test --test catalog` と `uv run --with pytest pytest vision/tests/test_prepare.py` で未実装の失敗を確認する。
- [ ] prepare.pyで固定版を `.local/upstream/` に取得し、HEADと利用ファイルのハッシュを検査する。上流のMIT・Apache-2.0と第三者通知を記録し、Python依存と開発用pytestをuvで固定。scripts/prepare.pyは検証したMashのPythonパスを実行時だけ追加し、mirroir-mcpは上流のビルド手順でローカル実行ファイルを準備する。日本版・共通テンプレート、OCRモデル、実行ファイルの不足を個別表示する。
- [ ] catalog.rsで `.local/catalog.json` の `servants`、`ces`、`parties` を解決し、main.rsで `fgo check <yaml>` に接続する。不足時は追加先を表示する。
- [ ] `uv run python scripts/prepare.py` で初回準備し、両テストを再実行する。`uv run python scripts/prepare.py --offline` が準備済み環境で成功し、変更済み原本では失敗することを確認する。
- [ ] `git add -- scripts/prepare.py upstream.lock.json THIRD_PARTY_NOTICES.md pyproject.toml uv.lock src/{catalog,main,lib}.rs tests/catalog.rs vision/tests/test_prepare.py && git commit -m "Verify pinned dependencies and local catalog" -- scripts/prepare.py upstream.lock.json THIRD_PARTY_NOTICES.md pyproject.toml uv.lock src/{catalog,main,lib}.rs tests/catalog.rs vision/tests/test_prepare.py`

### Task 3: 保存画像からサポート候補を読み取る

**Files:** 作成 `vision/{worker,support}.py`、`vision/tests/test_rows.py`、`src/vision.rs`、`tests/vision.rs`。変更 `src/lib.rs`。

**Interfaces:** `Vision::observe(&mut self, frame: &Frame, catalog: &Catalog) -> Result<Observation>`。Frameは `id: u64` とPNGバイト列。Observationは同じid、画面種別、行ごとの矩形・名前・宝具・レベル・スキル3枠・表示パネル・礼装ID・凸・フレンド状態を持つ。判別不能値はOption。Pythonは `recognize(png: bytes, catalog: dict) -> dict`。

- [ ] `test_jp_select` で上流の `sidecar/cv-code/tests/test_data/screenshots/support/jp_select.png` を1440/1080/720pで読み、`assert levels == [100, 92]`、`assert crossed_matches == []`。日本版5枚・中国版6枚で設計書の結果を再現し、`assert masked == [None]*3`。`reject_wrong_id` で `assert!(reply(8, 7).is_err())`。
- [ ] `uv run pytest vision/tests/test_rows.py` と `cargo test --test vision` が未実装で失敗することを確認する。
- [ ] worker.pyでMashのCvSessionを1回初期化し、support.pyで `_find_supports` の詳細取得を有効化する。JP・共通テンプレートとOCRを読み込み、同じ行内で照合する。試作だけのマスク・中国版切替はテストに限定する。礼装とフレンド状態はTask 4まで不明を返す。
- [ ] vision.rsで標準入出力の1行1JSONを実装する。要求は `{id,pngBase64,catalog}`、応答は `{id,screen,rows}` または `{id,error}`。古いID、破損PNG、子プロセス終了をエラーにする。
- [ ] 両テストを再実行し、キャストリアとマーリンを各1件取得、別行の宝具との一致0件、通信異常時の操作0件を確認する。
- [ ] `git add -- vision/{worker,support}.py vision/tests/test_rows.py src/{lib,vision}.rs tests/vision.rs && git commit -m "Recognize saved support frames using Mash" -- vision/{worker,support}.py vision/tests/test_rows.py src/{lib,vision}.rs tests/vision.rs`

### Task 4: 全条件を満たすサポートを選ぶ

**Files:** 作成 `src/{mash,support}.rs`、`tests/support.rs`、`vision/tests/test_badges.py`。変更 `src/lib.rs`、`vision/support.py`。

**Interfaces:** `Vision::observe(&mut self, frame: &Frame, catalog: &Catalog) -> Result<Observation>` のrowsを使う。`support::choose(rows: &[Row], q: &Quest, search: &mut Search) -> Choice` はPick（候補IDと矩形）、Scroll、Refresh、Wait、Stopのいずれかを返す。Searchは同一出撃の更新回数・末尾・更新待ちを持つ。

- [ ] `same_row_only` で `assert_ne!(pick_id, Some(mixed_id))`。凸・未凸、フレンド・ゲスト・フォロー・不明を同じ名前の別行で検証。`skill_floor` で `assert!(accept([6,10,6],[6,10,6]))`、`assert!(!accept([6,10,6],[6,10,7]))`。数字不明、null指定、別パネル、空条件も検査する。`refresh_limit` で `assert_eq!(refreshes, 3)` と上限0を確認する。
- [ ] `cargo test --test support` と `uv run pytest vision/tests/test_badges.py` で未定義の判定を確認する。
- [ ] mash.rsで固定した `src-tauri/src/runner/support/requirements.rs` の `support_row_matches_level_requirements_with_progress` に接続する。固定版から検証済みの対象ファイルを `include!` または `#[path]` で専用モジュールに取り込み、必要な型変換だけを分離し、上流のテストも実行する。support.pyで同じ行内の礼装・凸・フレンド表示を抽出する。手本が不足する場合は不明を返す。
- [ ] support.rsで位置順に全条件の一致を要求する。別パネルは確認待ち、画面更新時は候補の途中経過を破棄。末尾まで不一致なら更新可能表示を待ち、上限で停止する。
- [ ] 両テストを再実行し、異なる行の情報を合わせた採用0件、最初の一致だけを選ぶことを確認する。
- [ ] `git add -- src/{lib,mash,support}.rs tests/support.rs vision/support.py vision/tests/test_badges.py && git commit -m "Filter support rows and bound refreshes" -- src/{lib,mash,support}.rs tests/support.rs vision/support.py vision/tests/test_badges.py`

### Task 5: 戦闘の進行と追撃を保存画像で再現する

**Files:** 作成 `src/battle.rs`、`vision/scenes.py`、`tests/battle.rs`、`vision/tests/test_scenes.py`。変更 `src/{lib,mash,vision}.rs`、`vision/worker.py`。

**Interfaces:** QuestとObservationを受ける。`battle::next(q: &Quest, state: &mut Battle, obs: &Observation) -> Decision`。共通型 `Decision::Act(Intent) | Wait | Stop(Reason) | Done` をlib.rsに置く。Intentは入力対象と期待画面を持つ。ObservationにWave、操作可否、スキル・宝具・カード、編成、結果画面を追加する。

- [ ] `stable_frame` で `assert_eq!(turns_after_repeats, 1)`。`wave_rules` で `assert_eq!(next_wave, 2)`、`assert_eq!(extra_turns, 1)`、`assert_eq!(unspecified, Stop(NoFollowUp))`。早期突破、同一Wave複数行、宝具不足、対象不明、勝利優先、同色左優先を含める。`test_scenes` で `assert unknown["screen"] == "unknown"`。
- [ ] `cargo test --test battle` と `uv run pytest vision/tests/test_scenes.py` で失敗を確認する。
- [ ] scenes.pyでMashの戦闘・結果認識を呼び、画面番号と操作可能な領域を返す。worker.pyとvision.rsの応答型を拡張する。画面上のWaveを確定できない場合は未知として扱う。
- [ ] mash.rsで `runner/actions.rs`、`attack.rs`、`coords.rs` の利用可能な判断を取り出す。battle.rsは操作結果確認後だけ手順を進める。スキル、対象、宝具を順番に処理し、合計3枚まで通常カードを補う。次Waveでは残り行を破棄し、追撃は指定回数とカード順を守る。対象なし・味方単体のみ許可し、特殊な複数選択、オーダーチェンジ、マスタースキルは初版では設定エラーとする。
- [ ] 両テストが通り、Tauri・ADBなしで戦闘開始から勝利まで予定した操作列が得られることを確認する。移植困難な機能と実画像がない画面は明記する。
- [ ] `git add -- src/{lib,battle,mash,vision}.rs vision/{worker,scenes}.py tests/battle.rs vision/tests/test_scenes.py && git commit -m "Replay battle actions and explicit follow-ups" -- src/{lib,battle,mash,vision}.rs vision/{worker,scenes}.py tests/battle.rs vision/tests/test_scenes.py`

### Task 6: りんごの使用候補を1個単位で決める

**Files:** 作成 `src/recovery.rs`、`tests/recovery.rs`。変更 `src/{lib,vision,mash}.rs`、`vision/scenes.py`、`vision/tests/test_scenes.py`。

**Interfaces:** `recovery::next(q: &Quest, used: &Usage, obs: &Observation) -> Decision`。Usageは種類別の確定数と予約数。ObservationにAP、在庫、選択中の種類、確認個数を追加する。確定入力のIntentは種類と個数を必須にする。

- [ ] `ordered_budget` で `assert_eq!(choices, [Copper, Bronze, Silver, Gold])` をYAMLのbronze、blue、silver、gold各1個で確認。`reject_unsafe` で `assert_eq!(confirm_count, 0)` を上限0、未指定、在庫不明、確認画面での種類違い、2個、Rainbowで検査。`test_recovery_dialog` で `assert observed.quantity == 1`。
- [ ] `cargo test --test recovery` と `uv run pytest vision/tests/test_scenes.py -k recovery` で未実装の失敗を確認する。
- [ ] scenes.pyとvision.rsで回復一覧・確認画面・消費後の値を返す。mash.rsには上流 `ap_recovery.rs` のアイテム識別と照合だけを接続する。
- [ ] recovery.rsでAP不足時にYAML順で残枠を調べる。在庫ゼロは次へ進み、不明なら停止。上流の固定優先順・0の無制限化を通さず、一覧と確認画面の双方が一致した1個だけを候補にする。予算終了なら待機せず停止する。
- [ ] 両テストを再実行し、使用後に不足が続く場合でも前回分の確認まで追加操作がないことを確認する。
- [ ] `git add -- src/{lib,vision,mash,recovery}.rs tests/recovery.rs vision/scenes.py vision/tests/test_scenes.py && git commit -m "Enforce ordered per-apple limits" -- src/{lib,vision,mash,recovery}.rs tests/recovery.rs vision/scenes.py vision/tests/test_scenes.py`

### Task 7: 消費予約と実行履歴を永続化する

**Files:** 作成 `src/journal.rs`、`tests/journal.rs`。変更 `src/lib.rs`、`Cargo.toml`、`Cargo.lock`。

**Interfaces:** Usageを保存。`Journal::open(root: &Path) -> Result<Journal>`、`start(&mut self, path: &Path, digest: &str) -> Result<Run>`、`resume(&mut self, id: &str, digest: &str) -> Result<Run>`、`apply(&mut self, id: &str, event: Event) -> Result<Run>`。Eventは出撃開始、勝利、中断、消費予約、確認済み消費、在庫照合、停止を区別する。Runに設定パス、出撃番号、完了数、Usage、停止理由、未解決の結果を持たせる。

- [ ] `crash_after_confirm` で再オープン時 `assert_eq!(remaining, 1)`（黄金2個のうち1個予約）、`assert!(!can_resend)`。`resume_guard` で `assert!(changed_asset.is_err())`。二重起動、設定変更、不明ID、未完了時の新規開始を拒否し、同じ勝利の二重登録は無視する。
- [ ] `cargo test --test journal` で失敗を確認する。
- [ ] journal.rsで `.local/runs.sqlite3` とプロセス単位のファイルロックを使用。設定本文と関連素材のハッシュを保存する。出撃結果は実行ID＋出撃番号で一意にし、確定入力前の予約はSQLiteトランザクションで先に永続化する。確認後のみ予約を使用済みに振り替える。
- [ ] 未確定時は在庫照合または本人による出撃成否の指定まで再開不可とする。記録不能時も入力を止める。
- [ ] `cargo test --test journal` で全例成功を確認する。
- [ ] `git add -- src/{lib,journal}.rs tests/journal.rs Cargo.toml Cargo.lock && git commit -m "Persist run progress and pending apple use" -- src/{lib,journal}.rs tests/journal.rs Cargo.toml Cargo.lock`

### Task 8: 保存画像で1周から連続出撃までつなぐ

**Files:** 作成 `src/runner.rs`、`tests/replay.rs`、`tests/data/routes.json`。変更 `src/lib.rs`、`src/mash.rs`。

**Interfaces:** `support::choose(rows: &[Row], q: &Quest, search: &mut Search) -> Choice`、`battle::next(q: &Quest, state: &mut Battle, obs: &Observation) -> Decision`、`recovery::next(q: &Quest, used: &Usage, obs: &Observation) -> Decision` を使う。`Runner::step(&mut self, obs: &Observation, elapsed: Duration, journal: &mut Journal) -> Result<Decision>` が1回につき最大1件を返す。

- [ ] `two_runs` で `assert_eq!((wins, repeats), (2, 1))`、`assert_eq!(refills_after_last_win, 0)`。`stop_reasons` で `assert_eq!(inputs_after_stop, 0)` を編成不一致、別クエスト、敗北、満杯、未知ダイアログ、通信エラーと120秒経過で検証する。
- [ ] `cargo test --test replay` で未定義の失敗を確認する。
- [ ] runner.rsでサポート→編成確認→戦闘→結果→同一クエスト連続出撃を接続する。編成確認省略は同じ連続出撃と確認できたときだけ。勝利を記録して回数を先に判定し、未達時のみMashの `results.rs` を介して再出撃候補を作る。AP不足は表示時だけ処理する。無制限でも停止条件は共通。
- [ ] routes.jsonにローカル画像の相対参照、時刻、期待操作を記録する。取得できない画面は合成Observationとして区別し、未検証の画像認識を列挙する。
- [ ] `cargo test --test replay` で期待列と完全一致し、実機への送信がないことを確認する。
- [ ] `git add -- src/{lib,mash,runner}.rs tests/replay.rs tests/data/routes.json && git commit -m "Replay complete quests and stop before excess refills" -- src/{lib,mash,runner}.rs tests/replay.rs tests/data/routes.json`

### Task 9: ミラーリングの座標と入力直前の確認

**Files:** 作成 `src/mirror.rs`、`tests/mirror.rs`、`tests/data/mcp.json`。変更 `src/{lib,vision}.rs`、`Cargo.toml`、`Cargo.lock`。

**Interfaces:** `Mirror::capture(&mut self) -> Result<Frame>`、`Mirror::send(&mut self, approved: CheckedIntent) -> Result<()>`。vision.rsのFrameにウインドウ識別子・位置・寸法、PNG寸法、ゲーム矩形を追加。Observationに元の寸法・位置とIDを引き継ぐ。保存画像にはローカルの仮想ウインドウを割り当てる。`guard(before: &Observation, now: &Observation, intent: Intent) -> Result<CheckedIntent>` だけが送信用の値を生成する。

- [ ] `retina_once` でPNG 2400×1200、左右余白各120、ウインドウ1200×600の正規化位置(0.25,0.5)に対し `assert_eq!(points, (330,300))`。`stale_capture` で `assert_eq!(sent, 0)` を対象切替、移動、倍率変更、黒画面、縦向き、接続断、ロック、古い応答、対象候補の移動で検査する。
- [ ] `cargo test --test mirror` が失敗することを確認する。
- [ ] mirror.rsで固定版のMCP初期化とローカルstdio通信を実装。画面・接続情報の読取、tap、swipeだけを許可する。実測したゲーム領域内の相対座標を余白込みの画素に変換し、各軸の画素数とポイント数の比で一度だけ割る。ポイント指定時にimage_sizeを併用しない。
- [ ] guardで直前の再取得結果と対象の意味・位置を照合する。スワイプには `expect_change` をつけ、無変化時に暗黙の再送がないことを固定版で確認する。入力の応答不明時は再試行しない。
- [ ] `cargo test --test mirror` で模擬MCPの送信回数・引数を照合する。
- [ ] `git add -- src/{lib,mirror,vision}.rs tests/mirror.rs tests/data/mcp.json Cargo.toml Cargo.lock && git commit -m "Guard mirroring coordinates and single input delivery" -- src/{lib,mirror,vision}.rs tests/mirror.rs tests/data/mcp.json Cargo.toml Cargo.lock`

### Task 10: CLIの読取・開始・停止・手動再開

**Files:** 作成 `src/session.rs`、`tests/cli.rs`。変更 `src/{lib,main}.rs`、`Cargo.toml`、`Cargo.lock`。

**Interfaces:** `session::execute(cmd: Command, root: &Path) -> Result<ExitCode>` がTask 2のcheck、Task 3のobserve、Task 7のJournal、Task 8のstep、Task 9のcapture・guard・sendを接続する。CommandはCheck、Inspect、Run、Resume。確認待ちの解決はResumeの対話内で行う。

- [ ] 模擬MCPで `inspect_only` は `assert_eq!(input_calls, 0)`、`cancel_between_check_and_send` は `assert_eq!(after_cancel, 0)`、`resume_same_budget` は `assert_eq!(used_before, used_after)`。起動時に戦闘中なら再開を拒否する。
- [ ] `cargo test --test cli` で未実装コマンドの失敗を確認する。
- [ ] main.rsとsession.rsに `fgo inspect <yaml>`、`fgo run <yaml>`、`fgo resume <実行ID>` を接続。inspectは候補別に一致・不一致・不明の根拠を表示する。runとresumeはサポート選択を確認し、実行ID、完了数、Wave、使用数、停止理由を表示する。
- [ ] session.rsで照合→必要時の消費予約→中断フラグ再確認→1入力→読戻しを直列化する。Ctrl+Cは待機中も有効にし、子プロセスを終了する。再開時は設定・手本と元の残枠を照合する。未確定の出撃を完了・中断のどちらにしたか記録し、消費不明なら在庫照合が済むまで止める。
- [ ] `cargo test --locked`、`uv run --frozen pytest vision/tests`、`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` で失敗0件を確認する。実画像の不足やスキップは別記する。
- [ ] `git add -- src/{lib,main,session}.rs tests/cli.rs Cargo.toml Cargo.lock && git commit -m "Expose inspect run and guarded resume commands" -- src/{lib,main,session}.rs tests/cli.rs Cargo.toml Cargo.lock`

### Task 11: Macでの確認と利用手順

**Files:** 変更 `README.md`。作成 `docs/verification.md`、`tests/device.rs`。手元の画面と実行IDは保存対象外。

**Interfaces:** 上記4コマンドとTask 9のMirrorを使用する。確認結果は対象コミット、端末条件、観測した画面、期待値、実測、未確認理由を区別する。

- [ ] tests/device.rsの `safe_gestures` を `#[ignore]` にし、実行時に操作の範囲を確認する。対象はサポート画面上で消費を伴わないクラスフィルター切替と一覧スクロールに限る。許可や対象を確認できなければ入力前に中止する。
- [ ] READMEに固定版の準備、ローカル登録例、権限、起動・停止・再開、規約上のリスク、非対応操作を書く。初回利用者の手順で `cargo run --locked -- check examples/quest.yaml` を実行し、参照を外した場合に不足先と非ゼロ終了を確認する。
- [ ] 登録後にcheckが成功してから、本人が接続した横向き画面で `cargo run --locked -- inspect examples/quest.yaml` を実行する。候補、スキル、礼装・凸、フレンド限定を目視と比較し、無入力を確認する。接続不可なら原因と未確認項目を残す。
- [ ] [利用規約](https://www.fate-go.jp/info/userpolicy/index.html)上のリスクを説明し、本人が指定した範囲でのみ入力を行う。`cargo test --test device safe_gestures -- --ignored --nocapture` で1タップとスクロールを個別に読み戻し、`assert!(filter_changed && list_moved)` を確認する。判定違い、入力のずれ、切断時に入力が続く場合は出撃しない。
- [ ] 出撃の指定がある場合に限り、本人の編成に合うローカル設定で `apples: []` と `runs: 1`、次に `runs: 2` を検証する。実機の結果とログの完了数・再出撃回数・消費0個を照合する。無制限の例をそのまま実行しない。種類・個数を指定されていないりんごの実消費は行わない。
- [ ] docs/verification.mdにオフライン、実機読取、入力、出撃、回復の成否を別々に記載する。`git diff --check` と `git status --short` で画像・ローカル設定・鍵の混入がないことを確認する。未確認の項目は成功と数えない。
- [ ] `git add -- README.md docs/verification.md tests/device.rs && git commit -m "Document local setup and verified device behavior" -- README.md docs/verification.md tests/device.rs`
