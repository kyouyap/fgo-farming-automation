# macOS版 Fate/Grand Automata (FGA) 全機能・UI完全再現 設計書

**日付**: 2026-12-18
**対象リポジトリ**: `fgo-farming-automation`
**ステータス**: 設計レビュー待ち

---

## 1. 目的とスコープ

本リポジトリの Rust 自動化エンジン（`fgo`, `farm-status`, `panel-action`, `support-crops`, `detect-mode`）の上にかぶせる macOS アプリを、**本家 Android 版 Fate/Grand Automata (FGA) の全画面・全機能・全設定（`docs/epic2/settings.tsv` 全113項目および全8実行モード）を 1:1 で再現するネイティブアプリ** へ全面刷新する。

### 合意済みの設計方針

| 領域 | 合意内容 |
|---|---|
| アプリ構造 | **本家FGA 2層構造そのまま**：① FGA本体ウィンドウ（Home / Battle Configs / Skill Maker / More Options / Fine-Tune）＋ ② iPhoneミラーリング端に浮かぶ丸い `▶`/`■`/`⏸` フローティングオーバーレイ＆AutoDetect開始ダイアログ |
| 見た目・表記 | **構造・導線は本家FGA 100%同一、質感は macOS ネイティブ（日本語）**：SwiftUI/AppKit 標準コントロールでライト／ダーク自動追従 |
| 設定データ管理 | **FGAネイティブ JSON ストア ＋ 実行時に自動で実行用 YAML へ変換同期**：Android 版 FGA の Battle Config JSON インポート／エクスポート互換、既存 `.local/*.yaml` の取り込みにも対応 |
| macOS 固有の安全機構 | **普段の UI は 100% 純粋な本家 FGA**。未完了ランの再開・照合、聖晶石／令呪の確認、クエスト認識テンプレート不足は、該当する瞬間だけ標準モーダルで表示 |
| 技術構成 | **SwiftUI + AppKit ネイティブ刷新 ＋ 既存 Rust バイナリ5種**（外部ランタイム依存ゼロ、`swiftc -swift-version 5 -warnings-as-errors` ビルド、既存の `.app` バンドル・テスト基盤を維持） |

### スコープ外（本設計で変更しないもの）

- Rust エンジン本体の fail-closed 安全不変条件（SQLite 台帳 `.local/runs.sqlite3`、送信前フレーム照合、聖晶石・令呪の個別チャレンジ承認、オフライン検証時の実機非操作）。
- すでに検証済みの Rust 側 E2E 修正（`src/mirror.rs`, `src/native_vision/rows.rs`, `src/runner.rs`, `src/session.rs`）は維持し、UI 改修と混在させない。

---

## 2. 全体アーキテクチャ（2層構成）

```
┌─────────────────────────────────────────────────────────────────────────┐
│  Layer 1: FGA 本体ウィンドウ (NSWindow / SwiftUI NavigationStack)        │
│  ├─ Home (サーバー選択 / Battle Configs / More Options / Support Images │
│  │        / トラブルシューティング・権限診断 / サービス開始・停止 FAB)    │
│  ├─ Battle Configs 一覧 (検索 / サーバー絞込 / 複製 / FGA JSON 取込・書出)│
│  │   └─ Battle Config 詳細 (基本 / Skill Maker / Support / Cards / Spam │
│  │                          / 敵タゲ / レイド / 追跡素材)                │
│  ├─ More Options (ストレージ / 共通周回 / Fine-Tune / 高度な設定)        │
│  └─ Support Images 管理 & トラブルシューティング・権限診断                │
├─────────────────────────────────────────────────────────────────────────┤
│  Layer 2: フローティングサービス (AppKit NSPanel / 非アクティブ奪取)      │
│  ├─ iPhoneミラーリングウィンドウ追従 (CGWindowListCopyWindowInfo)        │
│  ├─ 円形フローティングボタン: 待機中 ▶ / 実行中 ■ + ⏸                    │
│  ├─ AutoDetect 開始ダイアログ (Battle + フレポ/箱/プレボ/鯖強化/スキル/   │
│  │                             礼装/サポ画像切出 + 手動モード切替)        │
│  ├─ 任意デバッグ認識枠オーバーレイ (click-through NSPanel)               │
│  └─ オンデマンド標準モーダル (一時停止・終了サマリー / 安全承認 /         │
│                               未完了ラン再開・照合 / テンプレート取得)    │
├─────────────────────────────────────────────────────────────────────────┤
│  Domain & Storage Layer (Swift)                                         │
│  ├─ FgaStore (prefs.json / battle_configs/*.json / Android FGA互換I/O)  │
│  ├─ FgaSkillCommand (FGA skillCommand 完全パーサ・シリアライザ)          │
│  └─ FgaYamlCompiler (BattleConfig + Prefs + Refill -> 実行用 YAML 同期) │
├─────────────────────────────────────────────────────────────────────────┤
│  Engine Bridge (既存 Rust バイナリ5種・サブプロセス実行)                  │
│  ├─ target/debug/fgo           (check / inspect / run / resume)         │
│  ├─ target/debug/farm-status   (状態取得 / 開始・停止・一時停止 / 承認 /  │
│  │                              Preflight / ResumeOptions / Settle)     │
│  ├─ target/debug/detect-mode   (--live 自動モード判別 / --live-regions)  │
│  ├─ target/debug/panel-action  (FP/箱/プレボ/鯖強化/スキル/礼装の実行)    │
│  └─ target/debug/support-crops (Support Image Maker 切出・FGA画像取込)   │
└─────────────────────────────────────────────────────────────────────────┘
```

### 2.1 macOS アプリライフサイクルと `Info.plist`

- **通常アプリ化（Dock 対応）**：`scripts/monitor/install.sh` の `LSUIElement` を `false`（キー削除）に変更し、FGA 本体ウィンドウを通常の macOS アプリとして Command+Tab・Dock から操作可能にする。
- **メニューバー補助アイコン（`NSStatusItem`）**：本体ウィンドウを閉じてもサービス（フローティング `▶`）が生きていれば常駐し、メニューバーから「本体ウィンドウを開く」「サービス開始／停止」「周回停止（`hidePlayButton` 有効時の緊急停止）」を行える。
- **バンドル互換性**：既存の `tests/monitor_bundle.sh` 契約（`CFBundleIdentifier = local.fgo.farmmonitor`、`Contents/MacOS/FarmMonitor`、`--check-workspace` オフライン検査、Python/JVM 依存ゼロ）を維持する。

---

## 3. Layer 1: FGA 本体ウィンドウ画面仕様

### 3.1 Home 画面（`FgaHomeView`）

- **上部ツールバー**：アプリタイトル「Fate/Grand Automata」、サーバー選択ピッカー（`JP / EN / TW / KR / CN`、`showGameServer` 連動）、ビルドバージョン表示。
- **メインメニュー（本家 FGA Home 構成そのまま）**：
  1. **周回設定（Battle Configs）**：設定一覧へ遷移。件数と現在選択中の設定名をサブタイトル表示。
  2. **詳細設定（More Options）**：ストレージ・共通周回・Fine-Tune・高度な設定へ遷移。
  3. **サポート画像管理（Support Images）**：サーヴァント・礼装・フレンド画像の閲覧・FGA 画像インポート・削除・整理（既存 `SupportImages.swift` を統合）。
  4. **トラブルシューティング / 権限診断**：iPhone ミラーリング接続確認、画面収録権限、ワークスペース・バイナリ診断、更新案内（既存 `UpdateNotice.swift` / `MonitorStart.swift` を統合）。
- **右下フローティングアクションボタン（FAB）**：
  - 停止中：緑色「▶ サービス開始」→ 権限・ミラーリング確認後、Layer 2 のフローティングオーバーレイを起動。
  - 稼働中：赤色「■ サービス停止」→ 実行中スクリプトがあれば確認の上停止し、オーバーレイを閉じる。

### 3.2 Battle Configs 一覧（`FgaBattleConfigListView`）

- ツールバー：`+ 新規作成`、サーバー絞り込み（すべて / JP / EN / TW / KR / CN）、検索欄、インポート（Android FGA JSON / 既存 `.local/*.yaml`）、複数選択エクスポート（Android FGA JSON）。
- 各行：設定名、サーバーバッジ、パーティ番号、スキルコマンド要約、メモ。コンテキストメニューで「複製」「エクスポート」「削除」。

### 3.3 Battle Config 詳細（`FgaBattleConfigDetailView`）

`BattleConfigCore` + `SupportPrefsCore` の全項目を本家 FGA のセクション順で配置する：

1. **基本設定**：`name`, `notes`, `server`, `party`（未指定 / 1〜15）。
2. **スキルコマンド**：`skillCommand` の生文字列プレビュー ＋ **「Skill Maker で編集」** ボタン（手動テキスト編集・バリデーションにも対応）。
3. **サポート選択（専用サブ画面含む）**：
   - `selectionMode`（First / Manual / Preferred）
   - `fallbackTo`（First / Manual / None）
   - `supportClass`（All / Saber / Archer / Lancer / Rider / Caster / Assassin / Berserker / Extra / Mix）＋ `alsoCheckAll`
   - `preferredServants`（サポート画像ライブラリから複数選択＋ドラッグ優先順）
   - `preferredCEs`（複数選択＋優先順）＋ `mlb`（最大解放のみ）
   - `friendsOnly` ＋ `friendNames`（フレンド名画像複数選択）
   - `maxAscended`, `skill1Max`, `skill2Max`, `skill3Max`
   - `grandServant`（冠位サーヴァント）, `bondCEEffect`（絆礼装効果）, `requireBothNormalAndRewardMatch`（通常礼装・報酬礼装の両方一致）
   - 候補別ルート（既存エンジン対応の `SupportRoute` を必要に応じ詳細展開可能）
4. **カード優先度・チェイン・シャッフル（専用サブ画面）**：
   - `cardPriority`（Wave 別：Weak/Normal/Resist × Buster/Arts/Quick のドラッグ並び替え、FGA 文字列 `WB, B, WA, ...` と完全互換）
   - `braveChains`（None / WithNP / AvoidEnding / Always）
   - `useChainPriority` ＋ `chainPriority`（Color / Mighty / Avoid 優先順）
   - `rearrangeCards`（Wave 別）
   - `useServantPriority` ＋ `servantPriority`（Wave 別・サーヴァント優先順）
   - `shuffleCards`（None / NoEffective / NoMatching）＋ `shuffleCardsWave`
5. **スパム・敵ターゲット・レイド・追跡素材**：
   - `spam`（前衛 1〜3 別のスキル 1〜3・宝具スパム設定：None / Spam / Danger、対象・Wave 条件）
   - `autoChooseTarget`（危険敵自動ターゲット）
   - `addRaidTurnDelay` ＋ `raidTurnDelaySeconds`
   - `materials`（97 種素材マルチ選択、`PanelMaterials.swift` のカタログを流用）

### 3.4 Skill Maker（`FgaSkillMakerView`）

本家 FGA と同じ **FGO バトル横配置** を macOS ネイティブシート／画面で再現する：

- **上部バー**：現在位置 `Wave X / Turn Y`、アクション履歴チップ列（タップで該当ステップへジャンプ・挿入・削除）、`↩ 1手戻す`、`クリア`、`完了`。
- **敵ターゲット行**：`敵1`〜`敵6`（任意タップでターゲット切替を記録）。
- **サーヴァント 3 列 × スキル 3 ボタン（`a`〜`i`）**：
  - クリック時に **対象選択サブシート** を表示：「対象なし（全体／自身）」「味方 1 / 2 / 3」「2体選択（例：メリュジーヌ・水着BB・エミヤ等）」「選択式スキル（選択肢 1〜3 ＋ 対象）」。
- **右端列（マスタースキル・オダチェン・令呪・Attack）**：
  - **マスタースキル 1〜3（`j`, `k`, `l`）**：単体対象選択サブシート対応。
  - **オーダーチェンジ（`x`）**：前衛 1〜3 ⇄ 後衛 1〜3 を選ぶ 6 枠グリッドモーダル。
  - **令呪**：NP 100% チャージ（対象 1〜3）※実行時は必ず Rust 側の安全承認モーダルを経由。
  - **Attack（宝具＆ターン遷移モーダル）**：宝具 1〜3 の発動順指定、通常カード枚数指定、**「次のターンへ」**、**「次の Wave へ」**、**「No-op / 待機（`0` / `n`）」**。

### 3.5 More Options / Fine-Tune（`FgaMoreOptionsView`, `FgaFineTuneView`）

`docs/epic2/settings.tsv` 全 113 項目のうち、グローバル設定を本家 FGA と同じ 4 カテゴリに収める：

1. **ストレージ・キャプチャ**：
   - `dirRoot`（FGA JSON ストア保存先フォルダ選択。Rust 実行時成果物の `.local/` との境界は 5.1 節参照）
   - `supportImagesExtractedVersion`（サードパーティ画像パックは `.app` に同梱せず、サポート画像管理／ガイド付き FGA 画像取込画面へ遷移する導線として動作し、キー値は `prefs.json` に保持）
   - `screenshotDrops`, `screenshotDropsUnmodified`, `screenshotBond`
   - `recordScreen`（録画ウィンドウ・範囲は既存 `DiagnosticMovie.swift` と連携）
2. **周回・サポート共通設定**：
   - `storySkip`, `withdrawEnabled`, `stopOnCEGet`, `stopOnFirstClearRewards`
   - `hideSQInAPResources`
   - `supportSwipesPerUpdate`, `supportMaxUpdates`
   - `skipServantFaceCardCheck`, `treatSupportLikeOwnServant`
3. **Fine-Tune（全項目＋「デフォルトに戻す」ボタン）**：
   - **類似度（%）**：`minSimilarity`, `mlbSimilarity`, `stageCounterSimilarity`, `npCardTypeSimilarity`, `npCardDetectionSimilarity`, `stageCounterNew`
   - **待機・クリック・スワイプ（ms / 倍率）**：`skillDelay`, `waitMultiplier`, `waitBeforeTurn`, `waitBeforeCards`, `waitAfterOrderChange`, `servantDetailsWait`, `clickWaitTime`, `clickDuration`, `clickDelay`, `swipeWaitTime`, `swipeDuration`, `swipeMultiplier`
   - **ゲーム領域**：`gameAreaMode`（自動 / カスタム）、`gameOffsetLeft`, `gameOffsetTop`, `gameOffsetRight`, `gameOffsetBottom`
   - ※ Rust `Quest` YAML に直接対応フィールドを持たない項目（`clickDuration`, `clickDelay`, `swipeDuration`, `swipeMultiplier`, `stageCounterNew`）は `prefs.json` にそのまま永続化・エクスポート互換を維持し、UI 上に「設定保存のみ（Rust エンジンは既定制御を使用）」の控えめな注記を添える。`gameOffsetLeft/Top/Right/Bottom` は `macBinding.mirrorCanvas.window` が紐付いている場合のみ縦横比固定の `MirrorCanvas.crop` へ変換する。
4. **高度な設定・オーバーレイ・macOS 接続**：
   - `debugMode`（認識領域のデバッグ枠オーバーレイ表示）
   - `hidePlayButton`（実行中のフローティング `▶`/`■` 非表示、メニューバーから停止可）
   - `autoStartService`（アプリ起動時に自動でサービス開始）
   - `showGameServer`, `checkForUpdates`, `onboardingCompletedVersion`
   - Android 専用キー（`useRootForScreenshots`, `useShizuku`）の扱い：JSON ストア互換のためフィールドは保持（インポート時にエラーにしない）しつつ、UI 上は macOS 対応項目 **「iPhone ミラーリング接続・画面収録権限診断」** に置き換える。

---

## 4. Layer 2: フローティングオーバーレイ & AutoDetect 開始ダイアログ

### 4.1 ウィンドウ追従と `NSPanel` 仕様（`FgaOverlayController`）

- **パネル属性**：`NSPanel` with `styleMask: [.borderless, .nonactivatingPanel]`, `level: .floating`, `collectionBehavior: [.canJoinAllSpaces, .fullScreenAuxiliary]`, `hidesOnDeactivate = false`。これにより **iPhone ミラーリングのフォーカスを奪わず**、常にミラーリング画面の端に重なる。
- **位置追従**：サービス稼働中、`CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)` で `com.apple.ScreenContinuity` のメインウィンドウ矩形を取得（200ms 間隔、またはウィンドウ変化時）。
  - ユーザーが円形ボタンをドラッグすると、iPhone ミラーリングウィンドウに対する相対座標（`playBtnLocation`）を保存し、ミラーリング移動・サイズ変更時も同じ相対位置へ追従する。
  - ミラーリングウィンドウが最小化・非表示のときは自動的に隠れ、復帰時に再表示する。
- **ボタン状態遷移**：
  - **待機中**：緑色の円形 `▶` ボタン（40×40pt）。クリックで `detect-mode --live` を実行し、AutoDetect 開始ダイアログを `▶` の横にポップアップ表示。
  - **実行中**：赤色の円形 `■` ボタン（即停止）＋ 小型の `⏸` ボタン（一時停止・経過確認・「この周回で停止」トグル）。`hidePlayButton == true` の場合は実行中のみ非表示にし、メニューバーアイコンで停止可能にする。
- **デバッグ枠オーバーレイ（`debugMode == true`）**：`ignoresMouseEvents = true` の透明 `NSPanel` をミラーリング矩形にぴったり重ね、`farm-status` の `recognition_area` または `detect-mode --live-regions` の矩形を描画する。

### 4.2 AutoDetect 開始ダイアログ（`FgaStartDialogView`）

`▶` クリック時に `detect-mode --live` を **現在選択中の単一 Battle Config 用生成 YAML（`--quest` 1件のみ）＋ 紐付け済み周回外ベースパネル YAML 群（`--panel`、モード別）** に対して実行し、現在の FGO 画面を自動判別して該当モードの設定ダイアログを開く（`detect-mode` は複数一致時にエラーとなるため、2件以上の `--quest` を同時指定しない）。また、サポート選択画面での既定は **Battle（周回開始）** とするため、`▶` の自動判別時は `--support-images` を渡さず、SupportImageMaker は開始ダイアログ右上のモード切替ドロップダウン（`scriptMode`）または Home 画面「サポート画像管理」から明示的に起動する。未紐付けモードや判別不能時も右上のモード切替ドロップダウンから手動選択できる。

| モード | 自動判別対象画面 | ダイアログ内設定項目（`settings.tsv` 1:1 対応） | 実行バックエンド |
|---|---|---|---|
| **Battle（通常周回）** | クエスト一覧 / サポート / パーティ / 戦闘 | Battle Config ラジオ一覧（＋編集リンク）、サーバー別 AP 回復（`selectedApple`, `rainbow/gold/silver/blue/copperAppleCount`, `waitAPRegen`, `refill`, `resources`、`hideSQInAPResources` 反映）、停止条件（`shouldLimitRuns`/`limitRuns`, `shouldLimitMats`/`limitMats`, `shouldLimitCEs`/`limitCEs`, `stopOnCEGet`, `stopOnFirstClearRewards`, `withdrawEnabled`） | `FgaYamlCompiler` → `farm-status control start` (`fgo`) |
| **FriendGacha（フレポ召喚）** | フレンドポイント召喚画面 | `shouldLimitFP`, `limitFP`（ベースパネル YAML の `profile` / `pool` / `max_points` を保持してパッチ） | `PanelSession` (`panel-action`) |
| **Lottery（ボックス抽選）** | ボックスガチャ画面 | `receiveEmbersWhenGiftBoxFull`、リセット条件（ベースパネル YAML の `profile` / `event` / `first_box` / `max_boxes` / `max_currency` を保持してパッチ） | `PanelSession` (`panel-action`) |
| **GiftBox（プレボ種火受取）** | プレゼントボックス画面 | `maxGoldEmberSetSize`, `maxGoldEmberTotalCount`（ベースパネル YAML の `profile` を保持してパッチ） | `PanelSession` (`panel-action`) |
| **ServantEnhancement（鯖強化）** | サーヴァント強化画面 | `shouldRedirectAscension`, `shouldPerformAscension`, `shouldRedirectGrail`（ベースパネル YAML の `profile` / `servant` / `max_qp` を保持してパッチ） | `PanelSession` (`panel-action`) |
| **SkillUpgrade（スキル強化）** | スキル強化画面 | スキル 1/2/3 目標 Lv（`panel-action --read-skills` で現在 Lv 取得＋ベースパネル YAML の `profile` / `servant` / `max_qp` / `materials` を保持してパッチ） | `PanelSession` (`panel-action`) |
| **CEBomb（礼装経験値作成）** | 概念礼装強化画面 | `ceBombTargetRarity`（ベースパネル YAML の `profile` / `target` / `goal` / `max_qp` を保持してパッチ） | `PanelSession` (`panel-action`) |
| **SupportImageMaker** | モード切替 / Home から起動 | 画面内のサーヴァント・礼装・フレンド名を切り出して名前入力・保存 | `support-crops --live` (`SupportImages.swift`) |

**周回外 6 モードのパッチ・永続ジョブ管理・Policy 制約ゲート規約**：
- `panel-action` は実行時に YAML **ファイルパス** を受け取り、`.local/actions/<job>.sqlite3` に YAML＋画像 SHA-256 ダイジェストと `Policy` を固定記録する（未確定レシートが残ったまま元 YAML を削除すると他ジョブまでブロックされる）。これを壊さず両立させるため、以下のルールを採用する：
  1. ダイアログ設定値がベースパネル YAML（`prefs.json` の `panelBindings[mode]`）と完全一致する場合は、ベース YAML ファイルをそのまま実行する（累積予算も継続）。
  2. ユーザーがダイアログで FGA パラメータ（`limitFP`, `maxGoldEmber*` 等）を変更した場合は、ベース YAML 内の相対テンプレート画像パスをすべて **絶対パス** へ解決し、`job:` を決定論的な派生 ID（`<baseJob>-<8hex>`）へ差し替えた **永続ジョブ YAML** を `<dirRoot>/panel_jobs/<mode>-<8hex>.yaml` へ書き出して実行する（新 `job:` のため累積上限はその設定バリアントとして新規開始する）。
  3. 生成した `panel_jobs/*.yaml` のパスは `prefs.json` の `activePanelJobs` に記録し、対応する `.local/actions/<job>.sqlite3` の全レシートが確定（`--check-result` / `--close-pending`）されるまで自動削除しない。
  4. **純粋 FGA トグルと Rust `Policy` 制約の橋渡しルール**：開始ダイアログの UI 自体は純粋な FGA トグルのまま表示・`prefs.json` へ保存し、コンパイル時に以下の決定論的ルールと `panel-action --validate-stdin` 検査を適用する。ベースパネル YAML が要件を満たさない場合は開始前にモーダル #5（`PanelTaskEditor`）でゲートする：
     - `ServantEnhancement`：`shouldRedirectAscension` と `shouldRedirectGrail` は Rust `Policy::Enhance.redirect` 上排他のため、`shouldRedirectAscension` 優先（UI トグルでも片方 ON 時にもう片方を OFF に連動）。`shouldPerformAscension == true` 時はベース YAML の `ascend_to`（未設定かつ再臨パネル定義ありなら既定 `4`）を継承し、再臨パネル未定義ならモーダル #5 でゲート。
     - `Lottery`：`receiveEmbersWhenGiftBoxFull == true` 時はベース YAML に `on_full`（`GiftPlan`）＋プレボ `profile.panels` が揃っていることを要求し、欠落時はモーダル #5 でゲート。
     - `CEBomb`：`ceBombTargetRarity`（`1`/`2`）差し替え後に `panel-action --validate-stdin` でベース YAML の `base_ids` / `materials` 整合性を検証し、不整合時はモーダル #5 でゲート。
  5. ベースパネル YAML が未紐付けのまま開始された場合は、4.3 節のモーダル #5 でベースパネル YAML の選択・編集（`PanelTaskEditor.swift`）へ誘導する。

### 4.3 オンデマンド標準モーダル（普段の UI には出さない）

普段は本家 FGA と完全に同じ画面のみを見せ、以下の 5 イベント発生時だけ標準モーダルを開く：

1. **一時停止／終了サマリーモーダル**：`⏸` タップ時または周回完了・停止時に表示。周回数・所要時間・平均周回時間・消費りんご・停止理由を表示。実行中一時停止時は `stopAfterThisRun`（「この周回で停止」）トグルを提供。
2. **安全確認モーダル（Battle の聖晶石・令呪・出撃ゲート）**：`farm-status` スナップショットに `confirmation`（`DeparturePrompt`）が入った瞬間に最前面表示。実機画面の確認メッセージと「承認／却下」を提示し、`farm-status {quartz|command-spell|departure}` へチャレンジ付きで応答する。
3. **周回外モード確認・結果照合モーダル（`PanelSession` 橋渡し）**：周回外 6 モード開始時に `panel-action` の fail-closed 契約に従い、① 読み取り専用プレビュー結果の表示 → ② 1回承認（`--approve-once`）またはバッチ承認（`--approve-batch --batch-limit 2..=100`）の確認 → ③ 未確定記録がある場合の `--check-result` / `--show-pending` / `--close-pending` 照合を標準モーダルで完結させる（既存 `PanelSession.swift` / `PanelResponse.swift` を再利用）。
4. **未完了ラン再開・照合モーダル**：`farm-status` が未完了の過去ラン（`unresolved` / `canCheckResume`、または別設定・CLI 実行によるブロッカー `別の設定の未完了実行があります`）を検知して新規開始がブロックされた瞬間だけ表示。「途中から再開（`ResumeOptions` 選択）」または「実機確認後に照合して終了（`farm-status settle`）」を選べる。
   - **別設定・CLI 未完了ランの特定**：`farm-status --profile <B>` は他プロファイルの未完了パス／ID を返さないため、ブロッカー検知時のみ Swift 側（`Monitor.swift`）が `.local/runs.sqlite3` を **読み取り専用** で参照して未完了ランの正規化 YAML パスと `run_id` を取得し、`farm-status --profile <blockingPath> --run <blockingRunId>` を照会してモーダル #4 内で直接再開・照合できるようにする。なお `confirm_departure: false` かつ有限周回数（`runs: N`）のランは Rust 仕様上途中再開対象外のため、照合・終了のみ提示する。
5. **macOS 紐付け・認識テンプレート不足モーダル（バインディング専用ピッカー＋既存エディタ誘導）**：Battle 開始前の `FgaYamlCompiler` / `fgo check` / `Preflight` で `macBinding`（`partyKey`, `apCost`, または有効化済み機能に対応する `flow` / `skill_choice_dialogs` / `loot.templates` / `command_spell` / `catalog.json` マッピング）や必須テンプレート PNG の不足が検出された瞬間、または周回外モードでベースパネル YAML が未紐付けの瞬間だけ表示する。
   - **責務の境界（軽量バインディング専用）**：このモーダルでは ① 既存 `.local/catalog.json` の `partyKey` / `ces` 選択、② 既存のキャリブレーション済み `.local/*.yaml` を `baseYamlPath` として継承指定、③ `apCost`（`1..=ap_cap`）入力、④ 個別 PNG 切り出し用の既存 `TemplateEditor.swift` / `SupportImages.swift` またはパネル編集用の `PanelTaskEditor.swift` 起動のみを提供する。新しい `.local/catalog.json` や複数矩形 `skill_choice_dialogs` / `command_spell` のビジュアル作成スタジオ自体は本スコープに含めない（既存の YAML/JSON キャリブレーション資産を `baseYamlPath` で継承利用する）。

---

## 5. データモデル・FGA JSON 互換・自動 YAML 同期

### 5.1 永続化ディレクトリ構成と `.local/` との境界

Rust 実行時成果物と Swift 側 FGA 設定ストアの責務を明確に分離し、二重管理・ドリフトを防ぐ：

- **Rust 実行時ルート（`<workspace>/.local/` 固定・変更なし）**：`runs.sqlite3`（実行台帳）、`catalog.json`（パーティ・礼装・テンプレート登録台帳）、`support-library/` および `servers/<code>/support-library/`（サポート画像ライブラリ）、ドロップ／絆スクショ、録画ファイル。これにより既存 Rust CLI（`fgo`, `farm-status`, `support-crops`）への破壊的変更をゼロに保つ。
- **Swift 管理の FGA 設定ストア（`prefs.json` の `dirRoot`、初期値 `<workspace>/.local/fga/`）**：

```
<dirRoot>/
├── prefs.json                  # グローバル設定 + サーバー別設定 + Refill + ServantEnhancement + panelBindings + activePanelJobs (全113キー)
├── battle_configs/
│   └── <uuid>.json             # 内部ストア形式 Battle Config JSON (+ 任意の macBinding メタ情報)
├── generated/
│   └── <uuid>-<8hex>.yaml      # コンテンツハッシュ付き不変 Quest YAML (未完了ラン参照中は削除・上書き禁止)
└── panel_jobs/
    └── <mode>-<8hex>.yaml      # ダイアログ変更時の永続 panel-action ジョブ YAML (未確定レシート解消まで保持)
```

- **不変 Battle YAML ライフサイクル**：`farm-status` は正規化 YAML パスと `digest` の一致で途中再開可否を判定するため、Battle 実行用 YAML は上書きせず内容ハッシュ付きファイル `<dirRoot>/generated/<uuid>-<8hex>.yaml` として書き出し、`.local/runs.sqlite3` 上で未完了ランが参照しているパスは上書き・削除しない（設定編集や開始ダイアログ変更を行っても既存未完了ランの再開を壊さない）。
- **サポート画像の取込・管理（`support-crops` 実契約準拠）**：`support-crops --import-fga` は単体フォルダ一括取込ではなく「保存済みサポート一覧スクショ PNG ＋ 単体 FGA 切り抜き PNG ＋ `--kind servant|friend` ＋ `--row` ＋ `--group`」を要求する。Rust を無改変で保つため、Android FGA 画像取込は **サーヴァント／フレンド向けのガイド付き「単体 FGA 画像＋保存スクショ」ウィザード** として実装し、概念礼装（CE）は既存のライブ／スクショ切り出しと `.local/catalog.json` の `ces` 管理を用いる（FGA 形式への逆書き出し・一括フォルダ取込は行わない）。

### 5.2 Android FGA JSON インポート／エクスポート互換（固定版 `972ff4c3` 実ワイヤ仕様）

- **正準エクスポート／インポート形式（固定版 Android FGA `972ff4c3469a2122da49054bb7210c29f15aa994` の `BattleConfigFile` / `BattleConfigCore.kt` / `SupportPrefsCore.kt` 完全準拠）**：
  - 単体ファイル（`.fga` / `.json`）は1設定の `SharedPreferences` マップを表すフラットな JSON オブジェクト、複数設定一括ファイルは同オブジェクトの JSON 配列とする。エクスポート時は `macBinding` を除外し、以下の実キー名・実型・実エンコーディングをそのまま読み書きする：
    - `autoskill_name` (String), `autoskill_cmd` (String), `autoskill_notes` (String)
    - `card_priority` (String: `CardPriorityPerWave`), `auto_skill_rearrange_cards` (String: `"T,F,..."`), `auto_skill_brave_chains` (String: `"None,WithNP,..."`)
    - `shuffle_cards` (String enum `ShuffleCardsEnum`), `shuffle_cards_wave` (Int)
    - `use_servant_priority` (Bool), `use_servant_priority_per_wave` (String: `"T,F,..."`), `servant_priority` (String: `ServantPriorityPerWave`)
    - `use_chain_priority` (Bool), `use_chain_priority_per_wave` (String: `"T,F,..."`), `chain_priority` (String: `ChainPriorityPerWave`)
    - `spam_x` (JSON 文字列化した長さ6の `List<ServantSpamConfig>`)
    - `autoskill_party` (文字列化 Int: `"-1"` または `"1"`〜`"15"`), `battle_config_mat` (String 配列: `MaterialEnum.name`), `battle_config_server` (String: `GameServer.serialize()` または `""`)
    - `auto_choose_target` (Bool), `add_raid_delay` (Bool), `raid_delay_seconds` (文字列化 Int)
    - Support キー：`support_friend_names_list` (String 配列), `support_pref_servant_list` (String 配列), `support_pref_ce_mlb` (Bool), `support_pref_ce_list` (String 配列), `support_friends_only` (Bool), `support_mode` (String enum), `support_fallback` (String enum), `autoskill_support_class` (String enum), `also_check_all` (Bool), `support_max_ascended` (Bool), `support_skill_max_1` / `support_skill_max_2` / `support_skill_max_3` (Bool), `support_grand_servant` (Bool), `support_bond_ce_effect` (String enum), `support_require_both_normal_and_reward_match` (Bool)
- **内部ストア形式（`battle_configs/<uuid>.json`）と両形式インポート**：
  - 内部ストアは Swift の型安全な `camelCase` 構造体（`FgaBattleConfig` ＋ 任意 `macBinding`）で保存し、`FgaStore` のインポータは **固定版 Android FGA `.fga`/`.json`（上記フラット形式）** と **内部 `camelCase` JSON** の双方を自動判別して読み込む（未知キーは安全に無視）。ZIP アーカイブは対象外とし、`.fga` / `.json`（単体／配列）を対象とする。
- **既存 `.local/*.yaml` インポート**：現在の `.local/christmas-2026-parade.yaml` 等を `FgaBattleConfig` へ取り込み、元の YAML パスを `macBinding.baseYamlPath` へ自動紐付けすることで、既存環境を即座に移行できる。

### 5.3 `skillCommand` ⇄ Rust `turns` 双方向コンパイラと `macBinding` 規約

- 本家 FGA の `AutoSkillCommand` 文法を完全サポートする AST（`[FgaSkillStep]`）を実装：
  - サーヴァントスキル `a`〜`i`（対象 `1`/`2`/`3`、2体対象、選択式スキル選択肢＋対象）
  - マスタースキル `j`, `k`, `l`（対象 `1`/`2`/`3`）
  - オーダーチェンジ `x<front><back>`（前衛 1〜3 × 後衛 1〜3）
  - 敵ターゲット `t1`〜`t6`
  - 宝具 `4`, `5`, `6`、通常カード枚数・No-op `0`/`n`
  - ターン区切り `,`、Wave 区切り `,#,`
- **`FgaMacBinding`（Battle Config 側メタ情報、Android FGA エクスポート時は除外）**：
  - `baseYamlPath`: 任意（既存 `.local/*.yaml` 取込時に設定し、キャリブレーション済みブロックを継承）
  - `partyKey`: `.local/catalog.json` に登録済みのパーティキー（パーティスクショ＋テンプレートディレクトリを供給）
  - `apCost`: クエスト消費 AP（`1..=ap_cap`、りんご／自然回復有効時に必須）
  - `flow`, `skillChoiceDialogs`, `lootTemplates`, `commandSpellProfile`, `mirrorCanvas`, `ceIdMap`, `actorIdMap`: 対応する FGA 機能（ストーリースキップ・撤退・礼装詳細/初回報酬停止・素材追跡・選択式/2体スキル・令呪・カスタム領域・礼装ID・スパム対象 `actor`）を有効にした際に必要なキャリブレーション定義
- **`confirm_departure` の決定論的ルール**：
  - 既定は **`confirm_departure: false`**（本家 FGA 同様の無停止放置周回）。
  - 起動時の AP 回復候補に聖晶石（`allow_quartz`）が含まれる場合、または `skillCommand` に令呪が含まれる場合は、`src/config.rs` / `src/command_spell.rs` の安全要件に従い **自動で `confirm_departure: true`** に昇格させる（令呪使用時はあわせて `runs: 1` を適用）。
- **キャリブレーション依存機能のゲート規約**：
  - `FgaBattleConfig` / `FgaPrefs` JSON 上は全 113 項目を常に編集・保存・エクスポート可能とする。
  - `FgaYamlCompiler` は、実行開始時に有効化されている機能に必要な `macBinding`（例：`partyKey`、りんご有効時の `apCost`、有効な `flow` / `loot.templates` / `skill_choice_dialogs` / `command_spell` / `ceIdMap` / `actorIdMap`）が揃っているかを検査し、**不足があれば実行前に 4.3 節の「macOS 紐付け・認識テンプレート不足モーダル」で止めて設定・切り出しへ誘導** する（未キャリブレーションの状態で不正 YAML を吐いたり実行中クラッシュさせない）。
- **変換の完全マッピング**（揃っている項目を Rust `src/config.rs` の `Quest` YAML へ決定論的に出力し、開始前に必ず `fgo check <generated.yaml>` を通す）：
  - `skillCommand` → `turns`（Wave / Turn 別の `actions`）
  - `support` → `support` (`mode`, `fallback`, `class`, `also_check_all`, `fga_preferred`, `max_swipes`, `max_refreshes`)
  - `cardPriority`, `braveChains`, `chainPriority`, `rearrangeCards`, `servantPriority`, `shuffleCards` → `fga_card_priority` / `card_order` / `shuffle`
  - `spam` → Rust トップレベルの `spam: BTreeMap<String, MemberSpam>`（`src/config.rs` で FGA `SkillSpam.kt` の `waves` / `always`・`danger` / `self`・`left`・`right`・オダチェン追従・追撃ターンを直接実装する仕組み。`macBinding.actorIdMap` で前衛 1〜3 を `actor` ID へ解決し、必須の `spam-<actor>-ready/spent/np`・`single-target` テンプレート不足時はモーダル #5 でゲートする。`turns[].auto_casts` は使用しない）
  - `materials`, `stopOnCEGet`, `stopOnFirstClearRewards`, `screenshotDrops`, `screenshotBond` → `loot` + `flow`
  - `Fine-Tune` 類似度・待機・操作速度・ゲーム領域 → `similarity`, `timing`, `canvas`
  - `recordScreen` → `recording`
  - 起動ダイアログのりんご＆周回上限 → `apples`, `runs`, `natural_ap_wait_secs`

### 5.4 Rust エンジンとのギャップ方針

- Rust 側の fail-closed 設計および既存 5 バイナリ（`fgo`, `farm-status`, `panel-action`, `support-crops`, `detect-mode`）の契約は変更しない前提とする（方針 A）。
- UI 専用設定（`hidePlayButton`, `playBtnLocation`, `autoStartService`, `showGameServer`, `checkForUpdates`, `onboardingCompletedVersion`, `hideSQInAPResources`）および Rust 未対応 Fine-Tune 項目（3.5 節記載）は Swift 側 JSON ストアで完全保持する。

---

## 6. モジュール構成（`scripts/monitor/`）

既存の `tests/monitor_bundle.sh` が `scripts/monitor/*.swift` を前提としているため、ファイル配置は `scripts/monitor/` 直下を維持し、責務ごとに明確に分割する。

### 6.1 再利用・維持する既存モジュール（IPC・低レベル処理・テスト互換境界）

- `Monitor.swift`：**`farm-status` エンジンブリッジおよび `-D FGO_MONITOR_TEST` テスト境界として維持**（`Monitor.controlArguments`, `Monitor.request`, `Snapshot`, `Selection`, `FarmRecognitionDisplay` の公開シンボルを保持しつつ、旧メニューバーポップオーバー UI は撤去して `FgaApp.swift` 以降の FGA UI へ委譲する）。これにより `tests/native_runtime.sh`（`tests/monitor_roundtrip.swift`）および `docs/epic2/settings-coverage.tsv` の既存参照を壊さない。
- `PanelWindow.swift`：モーダル #3（周回外 6 モードの確認・承認・結果照合）のホストウィンドウとしてそのまま維持（`tests/monitor_hosting.sh` の連結テスト互換を保つ）。
- `MonitorStart.swift`（ワークスペース・バイナリ・権限検査）
- `PanelResponse.swift`, `PanelSession.swift`, `PanelRegions.swift`, `PanelFarmRegions.swift`, `PanelMaterials.swift`, `PanelTaskEditor.swift`（周回外モード 6 種の実行・領域・素材カタログ）
- `SupportImages.swift`（`support-crops` 連携・切り出し・ガイド付き FGA 画像取込）
- `TemplateEditor.swift`（不足テンプレートのガイド付き切り出し）
- `ModeDetector.swift`（`detect-mode` 連携）
- `DiagnosticMovie.swift`（録画表示・管理）
- `UpdateNotice.swift`（更新チェック・通知）
- `QuestEditor.swift`, `QuestTurnHistory.swift`（既存 `.local/*.yaml` 互換読込・`QuestFileTest` 互換のパーサ資産を維持）

### 6.2 新設・刷新モジュール（FGA UI & ストア）

| ファイル | 責務 |
|---|---|
| `FgaModels.swift` | 全 113 設定キー・`FgaBattleConfig`・`FgaSupportPrefs`・`FgaPrefs`・`FgaServerPrefs`・`FgaScriptMode`・`FgaMacBinding` の `Codable` 定義 |
| `FgaStore.swift` | `prefs.json` / `battle_configs/*.json` の読み書き、固定版 `972ff4c3` Android FGA `.fga`/`.json` インポート／エクスポート、既存 `.local/*.yaml` インポート |
| `FgaSkillCommand.swift` | 本家 FGA `skillCommand` の完全パーサ・シリアライザ・バリデータ |
| `FgaYamlCompiler.swift` | `FgaBattleConfig` + `FgaPrefs` + 起動時 Refill/停止条件 → 不変 Quest YAML (`generated/<uuid>-<8hex>.yaml`) & 永続 Panel YAML (`panel_jobs/<mode>-<8hex>.yaml`) 生成＋`fgo check` / `panel-action --validate-stdin` 検証 |
| `FgaApp.swift` | アプリエントリ、`--check-workspace` ハンドラ、通常 `NSWindow` ＋ メニューバー補助アイコン、サービス稼働ライフサイクル |
| `FgaHomeView.swift` | Home 画面、サーバーピッカー、サービス開始／停止 FAB、トラブルシューティング・権限診断画面 |
| `FgaBattleConfigListView.swift` | Battle Configs 一覧、検索・サーバー絞込・複製・取込／書出 |
| `FgaBattleConfigDetailView.swift` | Battle Config 詳細画面（基本・Support 全項目・カード優先度／チェイン／シャッフル・スパム・敵タゲ・レイド・素材） |
| `FgaSkillMakerView.swift` | 本家 FGA 配置そのままの Skill Maker ＋ 全サブモーダル（対象・2体・選択式・オダチェン・Attack/宝具・令呪） |
| `FgaMoreOptionsView.swift` | More Options 全セクション＋ Fine-Tune 全パラメータ＋初期値リセット |
| `FgaOverlayController.swift` | `CGWindowListCopyWindowInfo` による iPhone ミラーリング追従、円形フローティング `▶`/`■`/`⏸` `NSPanel`、デバッグ枠オーバーレイ |
| `FgaStartDialogView.swift` | AutoDetect 開始ダイアログ（全 8 モード）＋ 一時停止／終了サマリー ＋ オンデマンド安全承認／中断再開／バインディング不足モーダル |

**試作ファイルの置換と既存テスト／監査表の更新方針**：
- 先行試作した3ファイル（`SkillMaker.swift`, `BattleConfigEditor.swift`, `QuestLibrary.swift`）は上記モジュール群へ完全に統合・削除する。
- それに伴い、`tests/monitor_offline.sh`（および `tests/data/SkillMakerTest.swift` / `tests/data/QuestFileTest.swift`）と `docs/epic2/settings-coverage.tsv` は新モジュール構成へ同期更新し、`tests/epic2_offline.sh`（`scripts/check_settings_coverage.py`・`tests/native_runtime.sh`・`tests/monitor_hosting.sh`・`tests/monitor_offline.sh`・`tests/monitor_bundle.sh`）をすべてグリーンに保つ。

---

## 7. 検証・テスト計画

### 7.1 自動オフラインテスト（`tests/monitor_offline.sh` & `tests/monitor_bundle.sh`）

すべてのテストは `swiftc -swift-version 5 -warnings-as-errors` でビルドし、実機接続・ネットワークなしで実行できることを必須とする：

1. **`FgaStoreTest`**：全 113 設定キーの JSON 往復永続化、Android FGA 単体／一括 JSON インポート・エクスポート往復、未知キー耐性、既存 `.local/*.yaml` インポート。
2. **`FgaSkillCommandTest`**：通常スキル・単体対象・2体対象・選択式スキル・マスタースキル・オダチェン・敵ターゲット・宝具・No-op・多段 Wave の `skillCommand` 文字列往復パース＆シリアライズ。
3. **`FgaYamlCompilerTest`**：`FgaBattleConfig` + `FgaPrefs` + Refill/停止条件から生成した YAML が実際の `target/debug/fgo check` をエラーなしで通過し、サポート・カード優先度・チェイン・シャッフル・スパム・タイミング・類似度・録画・報酬設定が期待どおり出力されることを検証。
4. **`FgaOverlayLogicTest`**：iPhone ミラーリング矩形移動・リサイズ時の相対座標クランプ、`playBtnLocation` 永続化、サービス状態遷移（待機 → 判別 → ダイアログ → 実行中 → 一時停止 → サマリー）、`hidePlayButton` 動作。
5. **既存テスト群の維持**：`MonitorStart`, `TemplateEditor`, `PanelRegions`, `PanelMaterials`, `PanelTaskEditor`, `SupportImages`, `UpdateNotice`, `ModeDetector`, `PanelSession`, および `tests/monitor_bundle.sh`（`.app` ステージング・`--check-workspace`・非依存チェック）がすべて通ること。
6. **Rust テスト群の維持**：`PATH="$HOME/.cargo/bin:$PATH" cargo test --offline --locked`（ライブラリ・結合テスト）がすべて通ること。

### 7.2 実機手動 E2E チェックリスト（実装完了後）

1. `scripts/monitor/install.sh` でインストールし、Dock から FGA 本体ウィンドウが開くこと。
2. 既存 `.local/christmas-2026-parade.yaml` をインポート → Skill Maker で編集・保存 → Android FGA JSON としてエクスポート＆再インポートできること。
3. Home の「▶ サービス開始」で iPhone ミラーリング端に丸い `▶` が出現し、ミラーリングをドラッグ移動しても自動追従し、フォーカスを奪わないこと。
4. `▶` クリックで AutoDetect 開始ダイアログが開き、Battle モードで 1 周完走 → `⏸` から「この周回で停止」および終了サマリーが表示されること。
5. フレポ召喚またはボックス／サポート画面で `▶` を押した際、該当モードが自動判別されて専用ダイアログが開くこと。
