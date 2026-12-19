# Issue #26 初回セットアップ・モード判別・浮動ボタン 実装計画

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Home の前提チェックリスト、▶ の判別結果と手動選択でも飛ばさない開始条件、浮動ボタン以外の停止入口を、SwiftUI に依存しない判定型の上に作る。

**Architecture:** 新規 `scripts/monitor/FgaSetupChecklist.swift` に純粋な判定型（チェックリスト、ミラーリング分類、判別結果、開始ダイアログ要約、停止入口）と環境の収集（`FgaSetupProbe`）を置く。`FgaApp.swift` のコーディネーターが事実を2秒ごとに集めて公開し、Home・開始ダイアログ・状況画面・メニューバーは判定結果を表示するだけにする。

**Tech Stack:** Swift 5 モード（`swiftc -swift-version 5 -warnings-as-errors`）、SwiftUI/AppKit、ApplicationServices（AX）、CoreGraphics。

**Spec:** `docs/superpowers/specs/2026-12-19-issue-26-setup-checklist-design.md`

## Global Constraints

- 作業はすべて `/Users/takuya.ogata/orca/fgo-farming-automation/.worktrees/issue-26-setup-checklist` で行う。
- 表示文言は日本語。本家の設定キー名は既存どおり括弧で併記してよい。
- テストで OS 権限を要求・変更しない（`CGRequestScreenCaptureAccess`、`AXIsProcessTrustedWithOptions` の prompt を呼ばない）。`FgaSetupProbe` はテストから呼ばない。
- Rust のコードは変更しない。
- `@State` を含むファイルはシム経由でしか型検査できない。新しい判定ロジックは `FgaSetupChecklist.swift`（`@State` なし）に置く。
- #25 と同じ行の変更は `install.sh` の `swiftc` 行と `tests/monitor_offline.sh` の件数行だけにする。`FgaOverlayController.swift`・`FgaModels.swift`・`FgaMoreOptionsView.swift`・`FgaYamlCompiler.swift` は変更しない。
- Swift 単体テストの実行形（`tests/monitor_offline.sh` の `compile_test` と同じ）:
  `/usr/bin/swiftc -swift-version 5 -warnings-as-errors -module-cache-path "$S/modules" scripts/monitor/{FgaModels,FgaOverlayController,MonitorStart,FgaSetupChecklist}.swift tests/data/FgaSetupChecklistTest.swift -o "$S/FgaSetupChecklist" && "$S/FgaSetupChecklist"`（`S=/private/tmp/claude-501/s/651031161388/scratchpad/i26`）
- シム経由の全体コンパイル: `/private/tmp/claude-501/s/651031161388/scratchpad/swiftui_shim/typecheck_monitor.sh <worktree>`（`compile passed` で合格）。

## Review Focus

1. `detect-mode` の失敗出力が複数行（`Error: …` の後に `Caused by:`）→ 見出しは最初の理由行だけを使う。
2. 終了コード0なのに標準出力が空・JSONでない・`mode` が未知 → 未知画面として扱い、前回のモードへ黙って戻さない。
3. リポジトリのパスに空白や `'` がある → コピーするコマンドがそのまま貼り付けて動く引用になる。
4. `catalog.json` が壊れている・`parties` が辞書でない → 落ちずに「登録情報なし」として案内する。
5. 終了済みの古いスナップショットが残ったまま浮動ボタンが待機 → 停止・一時停止の入口を有効にしない。

---

### Task 1: 判定型とその単体テスト

**Files:**
- Create: `scripts/monitor/FgaSetupChecklist.swift`
- Create: `tests/data/FgaSetupChecklistTest.swift`
- Modify: `scripts/monitor/install.sh`（`swiftc` 行の `FgaOverlayController.swift` の直後に `scripts/monitor/FgaSetupChecklist.swift` を追加）
- Modify: `tests/monitor_offline.sh`（`FgaOverlayLogic` の直後に `compile_test FgaSetupChecklist scripts/monitor/{FgaModels,FgaOverlayController,MonitorStart,FgaSetupChecklist}.swift` と実行行。件数を `14 harnesses` に）

**Interfaces:**
- Consumes: `FgaScriptMode`・`FgaGameServer`・`FgaBattleConfig`・`FgaRefillPrefs`（FgaModels）、`FgaOverlayState`・`FgaOverlayGeometry.shouldShowFloatingButton`（FgaOverlayController）、`RecoveryGuidance.next`（MonitorStart）。
- Produces:
  - `enum FgaMirrorStatus: String, CaseIterable { notInstalled, notRunning, appHidden, noWindow, visible, tooSmall, minimized, otherSpace, offscreen }`、`static let ownerNames: Set<String>`（"iPhone Mirroring"・"iPhoneミラーリング"）、`static let bundleIdentifier = "com.apple.ScreenContinuity"`、`static func classify(installed: Bool, running: Bool, hidden: Bool, windows: [FgaMirrorWindow], minimized: Bool?) -> FgaMirrorStatus`、`var label: String`
  - `struct FgaMirrorWindow: Equatable { var onscreen: Bool; var size: CGSize }`（表示判定は 200×200pt 以上）
  - `enum FgaPartyRegistration: Equatable { unbound, noCatalog, unregistered(String), imageMissing(String), ready(String) }`
  - `struct FgaBattleSetup: Equatable { configId: String; configName: String; party: FgaPartyRegistration; previewExists: Bool }`、`static func registrationDirectory(server: FgaGameServer) -> String`（JP は `.local`、他は `.local/servers/<rawValue小文字>`）、`static func evaluate(config: FgaBattleConfig, baseYamlText: String?, catalogData: Data?, fileExists: (String) -> Bool) -> FgaBattleSetup`（`fileExists` は登録先からの相対パス。パーティ名は `macBinding.partyKey`→ベースYAML最上位 `party:`。手本の場所は `party_templates[party]` か `templates`、確認するのは `<dir>/preview.json`）
  - `struct FgaSetupFacts: Equatable`（`static let helperNames = ["fgo", "farm-status", "support-crops", "panel-action", "detect-mode"]`、`workspacePath: String`、`missingHelpers: [String]`、`screenCapture: Bool`、`accessibility: Bool`、`mirror: FgaMirrorStatus`、`serviceRunning: Bool`、`hidePlayButton: Bool`、`battle: FgaBattleSetup?`、`stoppedRunKind: String?`。既定値は「何も揃っていない」）
  - `enum FgaPrivacyPane { screenCapture, accessibility }`、`var settingsURL: String`（既存トラブルシューティング画面と同じ `x-apple.systempreferences:` URL）
  - `enum FgaGuide: String { setup = "docs/macos-fga-setup.md", registration = "README.md" }`
  - `enum FgaSetupAction: Equatable { copyCommand(String), openMirroring, openPrivacySettings(FgaPrivacyPane), openStoppedRun, startService, openMoreOptions, openBattleConfigs, openBattleConfig(String), openTemplateEditor, openGuide(FgaGuide), recheck }`、`var label: String`
  - `struct FgaSetupItem: Equatable, Identifiable`（`Topic: String { helpers, screenCapture, accessibility, mirror, reconnect, service, floatingButton, battleConfig, materials, party, templates }`、`Status { ready, blocked, warning, info }`、`topic`・`title`・`status`・`detail`・`action: FgaSetupAction?`、`id = topic.rawValue`）
  - `enum FgaSetupChecklist { static func items(_ facts: FgaSetupFacts) -> [FgaSetupItem]; static func pending(_ facts: FgaSetupFacts) -> [FgaSetupItem]; static func serviceLine(_ facts: FgaSetupFacts) -> String; static func updateCommand(workspacePath: String) -> String }`
  - `struct FgaModeDetection: Equatable`（`Outcome { detected(FgaScriptMode, screen: String, recognitionOnly: Bool), unknownScreen(String), notRun(String) }`、`outcome`、`static func engineMode(_ name: String) -> FgaScriptMode?`、`static func interpret(status: Int32, stdout: Data, stderr: Data) -> FgaModeDetection`、`static func notRun(_ reason: String) -> FgaModeDetection`、`var detectedMode: FgaScriptMode?`、`func initialMode(fallback: FgaScriptMode) -> FgaScriptMode`、`var headline: String`、`var detail: String?`）
  - `struct FgaStartDialogSummary: Equatable { headline: String; detail: String?; isManualChoice: Bool; blockers: [FgaSetupItem]; warnings: [FgaSetupItem]; var canStart: Bool }`
  - `enum FgaStartDialog { static func requiredHelpers(_ mode: FgaScriptMode) -> [String]; static func missingMaterialSelection(config: FgaBattleConfig?, refill: FgaRefillPrefs) -> Bool; static func summary(detection: FgaModeDetection?, selected: FgaScriptMode, facts: FgaSetupFacts, selectedConfigId: String?, materialsMissing: Bool) -> FgaStartDialogSummary }`
  - `extension FgaRefillPrefs { var limitsAreDefault: Bool; mutating func resetLimits() }`
  - `struct FgaRunControls: Equatable`（`Entry: String { floatingButton, homeWindow, menuBar }`、`isLive`・`canStop`・`canPause`・`canResume`・`canStopAfterRun`・`stopAfterRunPending`・`floatingVisible: Bool`、`stopEntries: [Entry]`、`note: String?`、`static func evaluate(overlayState: FgaOverlayState, hasSelection: Bool, snapshotState: String?, processToken: String?, pauseState: String?, stopAfterRun: String?, mirrorFrame: CGRect?, hidePlayButton: Bool, permissionsGranted: Bool) -> FgaRunControls`、`static func overlayState(snapshotState: String) -> FgaOverlayState`）
  - `enum FgaSetupProbe { static func collect(workspaceRoot: URL, prefs: FgaPrefs, config: FgaBattleConfig?, serviceRunning: Bool, stoppedRunKind: String?) -> FgaSetupFacts; static func mirrorStatus() -> FgaMirrorStatus }`（バックグラウンドから呼べること。NSScreen を使わない。AX はウィンドウが画面外のときだけ、`AXUIElementSetMessagingTimeout` 0.5秒）

- [ ] **Step 1: 失敗するテストを書く**（`tests/data/FgaSetupChecklistTest.swift`、`@main enum FgaSetupChecklistTest`、`precondition` 形式）
  - `mirrorClassification`: 9状態すべて。`classify(installed:false, running:false, …) == .notInstalled`、`running:false → .notRunning`、`hidden:true → .appHidden`、`windows: [] → .noWindow`、`[onscreen 868×440] → .visible`、`[onscreen 150×150] → .tooSmall`、`[offscreen 868×440] + minimized:true → .minimized`、`minimized:false → .otherSpace`、`minimized:nil → .offscreen`。
  - `sixStates`: 基準の「全部揃っている」事実から、未導入（`missingHelpers=["fgo","farm-status"]`）、許可片方なし（`accessibility=false` のみ）、最小化（`.minimized`）、別Space（`.otherSpace`）、再接続（`stoppedRunKind="mirror_disconnected"`）、非表示設定（`hidePlayButton=true`）を作り、各々 `pending` が空でなく、全要素の `action != nil`。許可片方なしでは `.blocked` が `accessibility` の1件だけで、操作が `.openPrivacySettings(.accessibility)`。最小化・別Spaceの mirror 項目の操作は `.openMirroring`。再接続は `.openStoppedRun`。非表示設定は `floatingButton` 項目（`.info`、詳細に「メニューバー」を含む）。全部揃った事実では `pending` が空。
  - 同じ6状態それぞれで、実行中（`overlayState: .running, hasSelection: true, snapshotState: "実行中", processToken: "t", pauseState: "available", stopAfterRun: "available"`、矩形は最小化・別Spaceで nil、非表示設定は `hidePlayButton: true`）の `FgaRunControls` が `canStop` で、`stopEntries` に `.homeWindow` と `.menuBar` を含む。浮動ボタンが見えない場合は `note` が空でない。
  - `runControlRules`: `pauseState` が `available`→一時停止のみ、`paused`/`display_sleep`→再開のみ（権限なしなら再開不可で note あり）、`nil`→どちらも不可。`stopAfterRun` が `available`→可、`pending`→不可かつ `stopAfterRunPending`。`processToken: nil`→停止不可で note に「起動元」。`overlayState(snapshotState: "一時停止") == .paused`、`"実行中"`・`"応答確認"` は `.running`。
  - Review Focus 5: `overlayState: .idle, hasSelection: true, snapshotState: "停止", processToken: "t"` → `isLive == false`、`stopEntries` 空。
  - `detection`: `{"mode":"friend_points","screen":"friend_points_result","profile":"p.yaml"}` → `.detected(.friendGacha, …)`。8モード名すべての `engineMode` 対応（`battle`→`.battle`、`support_image_maker`→`.supportImageMaker`、`friend_points`→`.friendGacha`、`lottery`→`.lottery`、`gifts`→`.giftBox`、`servant_enhance`→`.servantEnhancement`、`skill_enhance`→`.skillUpgrade`、`craft_essence_enhance`→`.ceBomb`）。旧別名 `friend_gacha`・`gift_box`・`fp` は nil。`recognition_only: true` は detail に「画面判別用」。Review Focus 1: status 1、stderr `"Error: 登録済みの画面に一致しません\n\nCaused by:\n    x"` → `.unknownScreen("登録済みの画面に一致しません")`。Review Focus 2: status 0 で stdout 空・`"not json"`・`{"mode":"unknown_mode"}` → いずれも `.unknownScreen`。`initialMode(fallback: .lottery)` は検出時は検出モード、未知・未実行は `.lottery`。
  - `manualChoiceKeepsBlockers`: 権限なし事実で、`detection` を既知（周回）・未知・未実行・nil の4通りにして `selected: .battle` の `blockers` が同一で空でない。`selected` を判別と違うモードにすると `isManualChoice == true`。周回の blockers に画面収録・アクセシビリティ・`fgo`/`farm-status` 不足・ミラー非表示・周回設定なし（`selectedConfigId: nil`）・追跡素材未選択（`materialsMissing: true`）が出る。周回外（`.friendGacha`）はアクセシビリティなしだけなら `canStart == true` で warnings に含む、画面収録なしは blocker。`.supportImageMaker` は `support-crops` 不足だけが blocker。
  - `refillReset`: `limitsAreDefault` は既定で真。`shouldLimitRuns=true, limitRuns=5, shouldLimitMats=true, limitMats=3, shouldLimitCEs=true, limitCEs=2` で偽、`resetLimits()` 後は3つのフラグが偽・3つの数が1・`resources` は変わらない。
  - `battleSetup`: `registrationDirectory(.jp) == ".local"`、`(.en) == ".local/servers/en"`。パーティ未紐付け→`.unbound`。`catalogData: nil`→`.noCatalog`。Review Focus 4: `Data("not json".utf8)` と `{"parties":[]}` → `.noCatalog`。`{"parties":{"a":"a.png"}}` で `partyKey "b"` → `.unregistered("b")`、`"a"` で画像なし→`.imageMissing("a")`、あり→`.ready("a")`。ベースYAML `"party: a\n"` から解決できる。`party_templates: {"a":"t2"}` のとき `t2/preview.json` を見る。
  - `copyCommand`（Review Focus 3）: `updateCommand(workspacePath: "/Users/x/it's dir") == "cd '/Users/x/it'\\''s dir' && scripts/monitor/install.sh --runtime-only"`。

- [ ] **Step 2: テストが失敗することを確認**
  Run: Global Constraints の Swift 単体テスト形。Expected: `FgaSetupChecklist.swift` がないためコンパイル失敗。

- [ ] **Step 3: `scripts/monitor/FgaSetupChecklist.swift` を実装**（Interfaces のとおり。チェックリスト項目の順と状態・操作は spec 5.2、開始ダイアログの blockers/warnings は spec 5.3 の表、停止入口の条件は spec 5.4 の表に従う。再接続の詳細文は `RecoveryGuidance.next("mirror_disconnected")` を使う）

- [ ] **Step 4: テストが通ることを確認し、変異確認**
  Run: 同上。Expected: `FgaSetupChecklistTest passed`。続けて、`FgaRunControls` の一時停止条件を `pauseState != nil` に、`FgaStartDialog.summary` の blockers を判別成功時だけ空にする変異をそれぞれ一時的に入れて失敗を確認し、元に戻す。

- [ ] **Step 5: `install.sh`・`tests/monitor_offline.sh` を更新し、シム経由の全体コンパイルが通ることを確認**

- [ ] **Step 6: Commit**
  `git add scripts/monitor/FgaSetupChecklist.swift tests/data/FgaSetupChecklistTest.swift scripts/monitor/install.sh tests/monitor_offline.sh docs/superpowers/specs/2026-12-19-issue-26-setup-checklist-design.md docs/superpowers/plans/2026-12-19-issue-26-setup-checklist.md`
  `feat(monitor): add setup checklist, start readiness and run-control models`

### Task 2: アプリへの接続（Home・開始ダイアログ・状況画面・メニューバー）

**Files:**
- Modify: `scripts/monitor/FgaApp.swift`
- Modify: `scripts/monitor/FgaHomeView.swift`
- Modify: `scripts/monitor/FgaStartDialogView.swift`

**Interfaces:**
- Consumes: Task 1 の型すべて。
- Produces（`FgaAppCoordinator`）: `@Published var navigationPath: [FgaRoute]`、`@Published private(set) var setupFacts: FgaSetupFacts`、`@Published private(set) var lastDetection: FgaModeDetection?`、`var runControls: FgaRunControls`、`func refreshSetupFacts()`、`func perform(_ action: FgaSetupAction)`、`func pauseActiveRun()`、`func resumeActiveRun()`、`func selectBattleConfig(_ id: String)`、`func openBattleConfigInMain(_ id: String)`、`func resetStopLimits()`。

- [ ] **Step 1: コーディネーター**（`FgaApp.swift`）
  - `navigationPath` を追加し、`FgaRootView` の `@State path` をこれに置き換える。
  - `refreshSetupFacts()`: `FgaSetupProbe.collect` をバックグラウンドで実行（重複実行しない）し、メインで `setupFacts` に反映。`init` で2秒間隔のタイマーを始め、`startService`・`stopService`・`persistPrefs`・`saveBattleConfig`・`selectBattleConfig` の後にも呼ぶ。`stoppedRunKind` は `pendingUnresolved?.snapshot.stopKind`。
  - `perform(_:)`: `copyCommand`→`NSPasteboard` に書いて `statusBanner` で知らせる。`openMirroring`→`NSWorkspace.openApplication`（`FgaMirrorStatus.bundleIdentifier`、activates）。`openPrivacySettings`→`settingsURL` を開く。`openStoppedRun`→`reopenStoppedRun()`。`startService`→`startService()`。`openMoreOptions`/`openBattleConfigs`/`openBattleConfig`→`navigationPath` を設定して `showMainWindow()`。`openTemplateEditor`→`TemplateEditor.open()`。`openGuide`→`workspaceRoot` 配下のファイルを開く。`recheck`→`refreshSetupFacts()`。
  - `runControls`: `FgaRunControls.evaluate` に `overlay.state`、`activeSelection != nil`、`activeSnapshot` の各値、`overlay.mirrorFrame`、`prefs.hidePlayButton`、`setupFacts.screenCapture && setupFacts.accessibility` を渡す。
  - `pauseActiveRun()`/`resumeActiveRun()`: `runControls.canPause`/`canResume` のときだけ `sendFarmControl("pause"/"continue", …)`。
  - `presentPauseOrSummaryDialog()`: 一時停止は `runControls.canPause` のときだけ送る。
  - `handleUpdatedSnapshot` の `.active`: 浮動ボタンの状態を `FgaRunControls.overlayState(snapshotState: snap.state)` にする。
  - `stopActiveRun()`: 対象がないときは、浮動ボタンが実行中・一時停止の場合だけ待機に戻す。
  - `sendStopAfterThisRun(_:)`: 有効化は `runControls.canStopAfterRun` のときだけ送る（既存の設定保存は維持）。
  - `handleOverlayPlayTapped`/`runDetectModeLive`: 戻り値を `FgaModeDetection` にし、照合対象なし・起動失敗は `.notRun`、それ以外は `interpret`。`lastDetection` を設定し、`lastDetectedMode = detection.initialMode(fallback: prefs.scriptMode)`。旧別名の対応表は削除。
  - `selectBattleConfig(_:)`: 現在サーバーの `selectedAutoSkillConfig` を保存。`openBattleConfigInMain(_:)`: `[.battleConfigs, .battleConfigDetail(id)]` へ移動。`resetStopLimits()`: 現在サーバーの `refill.resetLimits()` を保存。
  - メニューバー（`FgaAppDelegate`）: 「一時停止」「周回を再開」「この周回で停止」「実行中の自動操作を停止」「停止理由と再開を開く」を置き、`NSMenuItemValidation` で `runControls`・`pendingUnresolved` に応じて有効化。「この周回で停止」は予定済みなら `.on`。サービス項目の表題は状態で切り替える。

- [ ] **Step 2: Home**（`FgaHomeView.swift`）
  - 先頭に準備チェックリスト（`FgaSetupChecklist.pending` が空なら「準備OK」1行、そうでなければ項目ごとに状態・詳細・操作ボタン。見出しに「再確認」と「準備ガイド」）。
  - 実行中カード（`runControls.isLive` のとき）：停止、一時停止／再開、この周回で停止（予定済みなら表示のみ）、`note`。
  - トラブルシューティングのタイルの副題を `FgaSetupChecklist.serviceLine` にする。
  - `FgaRootView` は `coordinator.navigationPath` を使う。

- [ ] **Step 3: 開始ダイアログと状況画面**（`FgaStartDialogView.swift`）
  - 見出しの下に `FgaStartDialog.summary` の見出し・補足・手動選択の表示。
  - 周回設定の選択で `coordinator.selectBattleConfig`。「本体で編集」は `openBattleConfigInMain`（設定がないときは `perform(.openBattleConfigs)`）。
  - 停止条件の見出しに「すべてリセット」（`limitsAreDefault` なら無効、押すと `resetStopLimits()`）。
  - 下部に blockers（赤、操作ボタン付き）と warnings（橙）。OK は `summary.canStart` で有効化。`missingMaterialSelection` は `FgaStartDialog.missingMaterialSelection` を使う。
  - `FgaPauseSummaryModal`: 一時停止・再開・今すぐ停止・この周回で停止を `coordinator.runControls` で出し分ける。

- [ ] **Step 4: 検証**
  Run: シム経由の全体コンパイル（`compile passed`）、Task 1 の単体テスト、既存の `FgaOverlayLogic`・`MonitorStart`・`FgaStoppedRecovery`・`ModeDetector` の単体テスト。

- [ ] **Step 5: Commit**
  `git add scripts/monitor/FgaApp.swift scripts/monitor/FgaHomeView.swift scripts/monitor/FgaStartDialogView.swift`
  `feat(monitor): show setup checklist, detection result and alternate stop controls`

### Task 3: 利用者向けガイド

**Files:**
- Create: `docs/macos-fga-setup.md`
- Modify: `README.md`（「Mac の周回モニター」にガイドへのリンク。旧メニューバー表示の記述を「FGA」メニューと Home の実行中カードに直す）

- [ ] **Step 1: ガイドを書く**（spec 5.5 の構成。6状態ごとに「次の操作」「停止入口」の表。本家ランチャーとの差は、判別不能時の扱い・手動選択・設定編集・RESET ALL・SupportImageMaker の起動場所。言語・更新・ヘルプの差。検証範囲と実機未検証）
- [ ] **Step 2: Commit**
  `git add docs/macos-fga-setup.md README.md`
  `docs(monitor): add Mac setup guide and launcher differences`
