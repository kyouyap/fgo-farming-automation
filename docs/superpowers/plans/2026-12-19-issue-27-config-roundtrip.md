# Issue #27 周回設定の Android JSON・旧YAML往復とサーバー差 実装計画

- 設計: `docs/superpowers/specs/2026-12-19-issue-27-config-roundtrip-design.md`
- 状態: 自律判断（人間未レビュー）
- base: `cb9c5d1` / branch: `feat/issue-27-config-roundtrip`
- 実行方式: inline（`superpowers:executing-plans` + `superpowers:test-driven-development`）。全タスクが `FgaStore`・`FgaModels` の同じ型とキーごとの記録に依存し、独立して実装・却下できる単位がないため、サブエージェントへ分けない。

## 共通の約束

- Swift のロジックは SwiftUI に依存しないファイルに置く。`FgaStore.swift`・`FgaModels.swift` は新規ファイルに依存させない（既存ハーネスが2ファイルでコンパイルする）。
- Swift の単体検査は `tests/monitor_offline.sh` の `compile_test` と同じ `swiftc -swift-version 5 -warnings-as-errors` で、SwiftUI を含まないファイルだけをコンパイルして実行する。
- 新しいテストは、本番コードへ一時的な変異を入れて失敗することを確かめ、変異は戻す。
- `FgaYamlCompiler.swift`・`FgaApp.swift`・`FgaHomeView.swift`・`FgaStartDialogView.swift` は変更しない（兄弟 #36・#26）。`install.sh`・`tests/monitor_offline.sh` は新規ファイルとハーネスの追加だけにする。
- cargo は `export PATH="/opt/homebrew/opt/rustup/bin:$PATH"` を付けて実行する。`cargo fmt` で全体を整形しない。

## Task 1: Android の値の型と読み書きの修正

対象: `FgaModels.swift`、`FgaStore.swift`、`tests/data/FgaStoreTest.swift`

1. 失敗するテスト: `FgaStoreTest` の Android 取込で `autoskill_party: "12"` が編成13になること、`NoNPMatching`・`Default`・`Jp BFGO`・欠けた項目のある `spam_x` を読めること、未知キーが書出に戻ること。
2. `FgaWireValue`、`FgaWireOriginal`、`FgaBattleConfig.androidExtras`・`androidOriginals` を追加。`FgaGameServer.yamlCode` の `en` を `en` に、表示を `EN` にする。
3. `FgaStore` に Android キー表（37件、型・既定値・Mac の項目・扱い）と、キーごとの記録（`FgaTransferNote`）を返す読込 `decodeImportData` を追加し、`importAndroidFgaJSON` はその結果の設定を返す。
4. 書出 `androidWireMap` を Mac の値＋拡張キー＋元の値の復元で作る。`androidExportNotes` で Android に表せない Mac の値を列挙。`androidExportFiles` で1設定1ファイルの重複しない名前を作る。
5. 検査: `FgaStore` ハーネス、`FgaYamlCompiler`・`FgaLootSettings` ハーネス（既存の `NoMatching` 入力が通ること）。

## Task 2: 旧YAMLの読込と上書きしない追加

対象: `FgaStore.swift`

1. 失敗するテスト（Task 3 のハーネスで書く）: 旧YAMLの `notes`（ブロック形式）、`class_tab`、行頭の `- wave:`、変換できない行動・キーの列挙、予算の読取。
2. `importLegacyQuestYAMLWithNotes` を追加し、最上位キーと `support` 配下を設計 5.4 節の分類で記録する。スカラー値は引用符・行末コメントを正しく扱う。
3. `FgaLegacyBudget`（`apples`・`runs`・`natural_ap_wait_secs`）を読み、開始ダイアログで同じにする指定（`FgaServerPrefs`）を作る。取込では全体の設定を変えない。
4. `addImportedConfigs`: 新しい UUID、上書き禁止の書き込み、`battleConfigList` の末尾追加だけ、失敗時は今回のファイルを消す。

## Task 3: 取込確認一覧・紐付け不足・サーバーの対応状況

対象: 新規 `scripts/monitor/FgaConfigTransfer.swift`、新規 `tests/data/FgaConfigTransferTest.swift`、新規 `tests/data/fga_configs/*`

1. fixture: 固定版の形式で自作した `.fga` を JP・`Jp BFGO`・EN・`En BFGO`・CN・TW・KR 分と、旧YAML 1件。個人の設定・プレイヤー情報を含めない。
2. 失敗するテスト: 往復比較（`androidFixturesRoundTrip`）、列挙（`reportsListEveryLoss`）、上書きしない（`importNeverOverwrites`: 名前重複、キャンセル、旧実行中、設定ハッシュ変更）、サーバー（`serverReadiness`、`englishCompilesWithRustServerCode`）、旧YAMLの往復（`legacyYamlRoundTrip`）。
3. `FgaConfigTransfer.preview` / `commit`、`FgaBindingCheck`、`FgaServerReadiness`、表示用の節（`sections`）を実装。
4. 検査: 新ハーネスを `{FgaModels,FgaStore,FgaSkillCommand,FgaFineTune,FgaYamlCompiler,FgaConfigTransfer}` でコンパイルし、`target/debug/fgo` を渡して実行。

## Task 4: Rust 側の旧YAML意味比較

対象: 新規 `tests/config_roundtrip.rs`、`tests/data/fga_configs/legacy-quest.generated.yaml`

1. `FGA_TEST_LEGACY_ROUNDTRIP_YAML` があればそれを、なければコミット済みの生成例を読み、元の旧YAMLと `config::parse` で比べる。
2. 検査: `cargo test --locked --test config_roundtrip`（環境変数あり・なし）。

## Task 5: 画面

対象: `FgaBattleConfigListView.swift`、`FgaBattleConfigDetailView.swift`、`install.sh`、`tests/monitor_offline.sh`

1. 取込は確認シートを出し、「取り込む」で `FgaConfigTransfer.commit`、「キャンセル」で何もしない。
2. 書出は「Android FGA 用（1設定1ファイル）」と「Mac 用（1ファイル・並び順を保持）」を分け、Android で表せない値を書出後に示す。
3. 一覧の行と詳細のサーバー欄に対応状況を表示する。
4. `install.sh` の swiftc 行と `monitor_offline.sh` に新規ファイル・ハーネス・Rust 比較を追加。
5. 検査: シム経由の全体コンパイル。

## Task 6: 文書

対象: 新規 `docs/epic2/config-transfer.md`、`docs/epic2/servers.md`、`docs/epic2/README.md`、`docs/epic2/decisions.tsv`

- キー表（対応・保存のみ・変換不能・既定値）、衝突時の処理、旧YAMLの分類、サーバーの対応状況を記載。ユーザー名を含む絶対パスを書かない。

## Task 7: 最新 main の取り込みと最終検証

1. `git fetch origin && git merge --no-ff origin/main`。
2. clean な HEAD で `caffeinate -d -u cargo test --locked`、`uv run --frozen pytest vision/tests`、`cargo fmt --check`（既存20 hunk のみ）、`cargo clippy --all-targets -- -D warnings`、`git diff --check cb9c5d1..HEAD`、`nonui_harness.sh`、新ハーネス、シム経由の全体コンパイル、`cargo test --test config_roundtrip`（環境変数あり）。
