# Issue #26 初回セットアップ・モード判別・浮動ボタンの設計

- 日付: 2026-12-19
- 状態: 自律判断（人間未レビュー）
- Epic: #20 / Issue: #26（P1）/ base: main `c481cb1`
- 経路: 重量経路（architectural + high-risk）。Home・浮動ボタン・開始ダイアログの公開UIと利用者ガイドを再設計し、停止・一時停止の入口（入力保留の安全装置）に触れるため。
- 機能台帳: features.tsv の 6（起動画面とモード判別）、31（設定一覧・取込）、33（権限・起動・監視・停止・更新案内）、34（全モードの配布と起動）

## 1. 目的

Mac版の前提（iPhoneミラーリング、画面収録・アクセシビリティ、`target/debug` の補助プログラム、パーティ、手本）は、トラブルシューティング画面・開始時のバナー・README に分かれている。利用者が「次に何をすればよいか」「止めたいときどこを押すか」を一か所で判断できるようにする。

具体的には次を満たす。

1. Home に必要条件のチェックリストを置き、項目ごとに状態と次の操作（押すと実際に何かが起きるボタン）を出す。
2. ▶ の判別結果（既知モード・未知画面・判別しなかった理由）を開始ダイアログに出し、手動でモードを選んでも、そのモードの不足条件で開始を止める。
3. 開始ダイアログから設定編集（周回設定の詳細画面）を開けるようにし、停止条件をまとめて既定に戻すボタン（本家の RESET ALL）を置く。
4. 停止・一時停止・この周回で停止を、浮動ボタン以外（Home の実行中カード、メニューバー「FGA」）からも操作できるようにする。浮動ボタンが見えない状態でも停止入口を残す。
5. 本家ランチャーとの差、Mac専用の準備、言語・更新・ヘルプ形態の差を利用者向けガイドにまとめる。

## 2. 対象外・非目標

- Rust エンジン（`fgo`・`farm-status`・`detect-mode`・`panel-action`）の判定・安全不変条件の変更。送信直前の再照合、台帳、承認の仕組みは触らない。
- OS 権限の状態を変える操作の追加（TCC ダイアログを出す要求）。チェックリストからはシステム設定の該当画面を開くだけ。既存のトラブルシューティング画面の「画面収録の許可をリクエスト」は変更しない。
- Android 専用の仕組み（オーバーレイ権限、Shizuku、APK更新）の外見の複製。
- 周回外モードで開く「周回外の操作」画面へ生成YAMLを渡す改善（#34〜#39 の範囲）。
- 実機での見え方の検証。最小化・別Space・再接続は模擬状態での判定テストに留める。

## 3. 現状の問題（調査結果）

| 場所 | 問題 |
|---|---|
| `FgaApp.swift` `runDetectModeLive` | `detect-mode` は `battle`・`support_image_maker`・`friend_points`・`lottery`・`gifts`・`servant_enhance`・`skill_enhance`・`craft_essence_enhance` を返す（`src/native_vision/mode_detect.rs`）。Swift 側は `friend_gacha`・`gift_box` などの別名で照合しており、周回と `lottery` 以外は一致しない。不一致・未知画面・判別対象なしのいずれも、前回のモードへ黙って戻る |
| `FgaStartDialogView.swift` | 判別結果を表示しない。「本体で編集」は本体ウィンドウを前面に出すだけで設定を開かない。停止条件のリセットがない |
| `FgaApp.swift` `presentPauseOrSummaryDialog` | `pauseState == nil` のときに一時停止を送る。`farm-status` は実行中に `"available"` を返し、`Monitor.controlArguments` は `"available"` の場合だけ引数を作るため、⏸ を押しても一時停止が送られない |
| `FgaApp.swift` `handleUpdatedSnapshot` | `state == "実行中" && pauseState != nil` で浮動ボタンを一時停止表示にする。通常の実行中（`"available"`）で ⏸ が ▶ 表示になる |
| `FgaPauseSummaryModal` | `pauseState != nil` で「再開する」を出す。実行中でも出て、押しても `continue` の引数が作られない。「今すぐ停止」は `実行中` のときだけで、一時停止中に出ない。「この周回で停止」は保存済みの設定値を表示し、`farm-status` の `stopAfterRun`（`available`/`pending`）を見ない |
| メニューバー | 「実行中の自動操作を停止」は実行がなくても押せ、押すとサービス停止中でも浮動ボタンの状態を「待機」に変える。一時停止・この周回で停止の入口がない |
| Home | 前提条件は「トラブルシューティング」画面の中だけ。サービス開始後にミラーリングが最小化・別Spaceにあると、▶ が出ない理由と次の操作が分からない |
| README「Mac の周回モニター」 | メニューバーの「FGO 3勝 停止」など旧モニターの説明が残っている |

## 4. 比較案

### 案A（採用）: SwiftUI に依存しない判定型を新設し、ビューは表示だけにする

新しいファイル `scripts/monitor/FgaSetupChecklist.swift` に、環境の事実（`FgaSetupFacts`）から「チェック項目・次の操作・開始可否・停止入口」を決める純粋な型を置く。事実の収集（ファイル・権限・ウィンドウ一覧）は同じファイルの `FgaSetupProbe` に分け、テストでは呼ばない。Home・開始ダイアログ・一時停止画面・メニューバーは同じ判定結果を読む。

- 利点: この Mac（Command Line Tools のみ）で `swiftc` 単体テストができる。入口ごとに条件がずれる問題（上表の一時停止のずれ）を一か所で防げる。#25 が触る行と重ならない新規ファイルに主な変更を寄せられる。
- 欠点: `install.sh` の `swiftc` 行と `tests/monitor_offline.sh` の件数行は #25 と同じ行を変えるため、merge 時に手で統合する必要がある。

### 案B: 各ビューに直接条件分岐を書く

`FgaHomeView`・`FgaStartDialogView` の中で `CGPreflightScreenCaptureAccess` などを呼び、その場で分岐する。

- 利点: ファイル追加がなく差分が小さい。
- 欠点: `@State` を含むファイルはこの環境で単体テストできない。浮動ボタン・Home・メニューバーで同じ条件を三重に書くことになり、今回見つかった一時停止条件のずれを再発させやすい。不採用。

### 案C: Rust 側に前提チェックのサブコマンドを足す

`farm-status` などに準備状況のJSONを返す機能を足し、Swift は表示する。

- 利点: CLI 利用者も同じ診断を使える。
- 欠点: 画面収録・アクセシビリティの許可は GUI アプリに帰属するため、子プロセスからの判定は利用者が設定する対象と一致しない。ミラーリングの最小化・別Space・アプリ非表示の判定は AppKit 側の情報が必要。#25 が `src/session.rs` を変えており Rust 側の競合も増える。不採用。

### 初回案内の形

- 案A1: 本家のような初回オンボーディング画面（`onboardingCompletedVersion` で一度だけ表示）。
- 案A2（採用）: Home の先頭に常設のチェックリストを置く。すべて満たしたら1行に畳む。

Mac では再ビルドによる許可の失効、ミラーリングの最小化・切断など、前提が後から崩れる。一度だけの案内では足りないため A2 とする。`onboardingCompletedVersion` は本家JSONとの互換のため保持だけ続ける。

## 5. 設計

### 5.1 事実（`FgaSetupFacts`）

| 事実 | 値 | 収集方法（`FgaSetupProbe`） |
|---|---|---|
| `missingHelpers` | 見つからない補助プログラム名 | `target/debug/{fgo,farm-status,panel-action,support-crops,detect-mode}` の実行可能ファイルの有無 |
| `screenCapture`・`accessibility` | Bool | `CGPreflightScreenCaptureAccess()`・`AXIsProcessTrusted()`（読むだけ。許可要求はしない） |
| `mirror` | `FgaMirrorStatus` | 下記 |
| `serviceRunning`・`hidePlayButton` | Bool | 浮動ボタンの状態と設定 |
| `battle` | 選択中の周回設定のパーティ・手本の状態（なければ nil） | `catalog.json`・編成画像・`preview.json` の有無 |
| `stoppedRunKind` | 再開待ちの実行の停止理由 | `pendingUnresolved` の `stopKind` |
| `workspacePath` | リポジトリの絶対パス | コピー用コマンドに使う |

`FgaMirrorStatus` は次の8状態。分類は純粋関数 `FgaMirrorStatus.classify` で行い、入力は「導入済みか」「起動中か」「アプリが隠されているか」「所有者名が iPhoneミラーリングの通常ウィンドウ一覧（表示中か・大きさ）」「AX で最小化を確認できたか（不明なら nil）」とする。

| 状態 | 条件 | 次の操作 |
|---|---|---|
| `notInstalled` | `com.apple.ScreenContinuity` のアプリがない | 準備ガイドを開く |
| `notRunning` | 起動していない | iPhoneミラーリングを開く |
| `appHidden` | アプリが隠されている | iPhoneミラーリングを開く（表示） |
| `noWindow` | 通常ウィンドウがない | iPhoneミラーリングを開く |
| `visible` | 表示中で200×200pt以上（浮動ボタンの表示条件と同じ） | なし |
| `tooSmall` | 表示中だが200pt未満 | 再確認（大きさを戻す案内） |
| `minimized` | 画面外で、AX が最小化と答えた | iPhoneミラーリングを開く（最小化から戻す） |
| `otherSpace` | 画面外で、AX が最小化でないと答えた | iPhoneミラーリングを開く（そのSpaceへ移動） |
| `offscreen` | 画面外で、AX で区別できない | iPhoneミラーリングを開く |

AX の問い合わせは画面外のときだけ、タイムアウト0.5秒で行う。収集は2秒ごとにバックグラウンドで行い、メインスレッドで反映する。ウィンドウの所有者名は `FgaOverlayController.locateIPhoneMirroringFrame` と同じ「iPhone Mirroring」「iPhoneミラーリング」で照合し、浮動ボタンが出る条件と「表示中」を一致させる。

### 5.2 チェックリスト（`FgaSetupChecklist.items`）

項目の状態は `ready`（満たす）、`blocked`（すべての開始で必要）、`warning`（周回の開始や後続の検査で止まりうる）、`info`（設定上の注意）の4つ。`ready` 以外は必ず `action`（次の操作）を持つ。

| 順 | 項目 | 満たさないときの状態・次の操作 |
|---|---|---|
| 1 | 補助プログラム | blocked。`cd '<root>' && scripts/monitor/install.sh --runtime-only` をクリップボードへコピー |
| 2 | 画面収録 | blocked。システム設定の画面収録を開く。許可後にアプリを開き直す |
| 3 | アクセシビリティ | blocked。システム設定のアクセシビリティを開く |
| 4 | iPhoneミラーリング | blocked。5.1 の表のとおり |
| 5 | 再接続（停止理由が `mirror_disconnected` の実行がある） | warning。停止理由と再開を開く |
| 6 | サービス（▶） | 停止中なら info。サービスを開始 |
| 7 | 浮動ボタンの非表示設定 | `hidePlayButton` が有効なら info。停止入口（Home・メニューバー）を説明し、詳細設定を開く |
| 8 | 周回設定 | warning。周回設定の一覧を開く |
| 9 | パーティ（編成画像） | warning。未紐付け→周回設定の詳細を開く。`catalog.json` なし・未登録→登録手順（README）を開く。画像なし→テンプレート切り出しを開く |
| 10 | 手本（`templates/preview.json`） | warning。テンプレート切り出しを開く |

パーティ・手本は登録先（JP は `.local`、他サーバーは `.local/servers/<code>`）の `catalog.json` の `parties`・`party_templates` を読む。パーティ名は周回設定の `macBinding.partyKey`、なければベースYAMLの最上位 `party:` を使う。開始時の `fgo check` が最終判定であり、チェックリストは事前の案内に留める。

### 5.3 開始ダイアログ（`FgaStartDialog.summary`）

入力は判別結果、選択中のモード、事実、選んだ周回設定の有無、追跡素材の未選択（既存の判定を純粋関数へ移す）。出力は見出し・補足・手動選択か・開始を止める項目（blockers）・注意（warnings）。`canStart` は blockers が空のときだけ真。**blockers は判別結果に依存しない**（手動指定でも同じ条件で止める）。

| モード | blockers | warnings |
|---|---|---|
| 周回 | `fgo`・`farm-status` 不足、画面収録、アクセシビリティ、ミラーリング非表示、周回設定なし、追跡素材の未選択 | パーティ、手本、再接続 |
| 周回外6モード | `panel-action` 不足、画面収録、ミラーリング非表示 | アクセシビリティ（操作を承認する前に必要。`PanelSession` が送信時に確認） |
| サポート画像切り出し | `support-crops` 不足 | 画面収録・ミラーリング（保存PNGなら不要） |

既存の安全装置（周回設定のコンパイル時の紐付け画面、`sendFarmControl("start")` の権限確認、`farm-status` の開始前照合、`panel-action` の検査）は残す。ダイアログの blockers はその手前で止める追加の層である。

判別結果 `FgaModeDetection`:

- `detect-mode` の出力 `mode` を上記8つのモード名から `FgaScriptMode` に対応付ける。知らない名前は未知画面として扱う（別名は受け付けない）。
- 終了コードが0以外なら未知画面。標準エラーの最初の行から `Error: ` を除いて理由に使う。`Caused by:` があれば、最後の原因（番号 `N: ` を除く）を「（原因: …）」として添える。
- 照合する周回設定・周回外YAMLがない、または `detect-mode` を起動できない場合は「判別していない」と理由を出す。
- `recognition_only: true` の周回外YAMLは、一致しても「画面判別用のため開始できない場合がある」と補足する。
- 既知モードならそのモードを初期選択する。未知・未実行なら前回のモードを初期選択し、手動選択であることを見出しに出す。本家は一致しない画面を黙って周回として扱うが、Mac版は判別できなかったことを表示する。

ダイアログの追加:

- 「本体で編集」: 本体ウィンドウを前面に出し、選択中の周回設定の詳細画面へ移動する（ナビゲーションの経路をコーディネーターに持たせる）。
- 周回設定の選択: タップした設定をサーバー別の選択中設定として保存する（本家はランチャーを閉じるときに保存する）。チェックリストとダイアログが同じ設定を見るため。
- 停止条件の「すべてリセット」: 本家 `BattleLauncher.kt` の RESET ALL と同じく、周回数・素材・礼装の上限をオフにし、各数を1に戻す。既定値のときは押せない。

### 5.4 停止・一時停止・この周回で停止（`FgaRunControls`）

入力: 浮動ボタンの状態、選択中の実行があるか、`Snapshot` の `state`・`processToken`・`pauseState`・`stopAfterRun`、ミラーリングの矩形、`hidePlayButton`、権限。

| 判定 | 条件 |
|---|---|
| 実行中（live） | 選択中の実行があり、`state` が「実行中」「応答確認」「一時停止」、浮動ボタンが実行中か一時停止 |
| 停止できる | live かつ `processToken` がある（ないときは起動元で停止する案内） |
| 一時停止できる | 停止できる かつ `pauseState == "available"` |
| 再開できる | 停止できる かつ `pauseState` が `paused`/`display_sleep` かつ両方の権限がある |
| この周回で停止できる | 停止できる かつ `stopAfterRun == "available"`。`pending` なら「停止予定」と表示 |
| 浮動ボタンが見える | 既存の `FgaOverlayGeometry.shouldShowFloatingButton` |
| 停止入口 | 停止できるとき、浮動ボタン（見える場合）・Home の実行中カード・メニューバー「FGA」 |

条件は `Monitor.controlArguments` と旧ダッシュボードの判定と同じにし、押せるボタンは必ず引数を作れる状態に限る。浮動ボタンの一時停止表示は `state == "一時停止"` のときだけにする。

入口ごとの変更:

- 浮動ボタン ⏸: 一時停止できるときだけ一時停止を送り、状況画面を開く。
- 状況画面（`FgaPauseSummaryModal`）: 一時停止・再開・今すぐ停止・この周回で停止を上の判定で出す。
- Home: 実行中カード（停止・一時停止／再開・この周回で停止と、浮動ボタンが見えない理由）。
- メニューバー: 「一時停止」「周回を再開」「この周回で停止」「実行中の自動操作を停止」「停止理由と再開を開く」を追加・整理し、判定に応じて押せる・押せないを切り替える（`NSMenuItemValidation`）。
- `stopActiveRun`: 送る対象がないとき、サービス停止中の浮動ボタンを「待機」に変えない。

### 5.5 利用者向けガイド

`docs/macos-fga-setup.md` を新設し、README の「Mac の周回モニター」からリンクする。内容は、Mac専用の準備（本家の Android 前提との対応表）、チェックリストの読み方と6状態（未導入・許可片方なし・最小化・別Space・再接続・非表示設定）ごとの次の操作と停止入口、本家ランチャーとの差、言語・更新・ヘルプ形態の差、検証範囲。README の旧メニューバーの説明を現在の「FGA」メニューに直す。

## 6. 受入条件と実装・テストの対応

| 受入条件 | 実装 | テスト（`tests/data/FgaSetupChecklistTest.swift`） |
|---|---|---|
| 未導入・許可片方なし・ミラー最小化・別Space・再接続・非表示設定の各状態で、次の操作と停止入口がある | `FgaSetupChecklist.items`、`FgaRunControls.evaluate`、Home・メニューバー | 6状態の模擬事実ごとに、`ready` でない項目が操作を持つこと、実行中なら停止入口に Home とメニューバーが含まれること、浮動ボタンが見えないときは理由が出ること |
| 押しても何も起きない状態を残さない | 判定で押せる条件を `controlArguments` と揃える。メニュー項目の有効・無効。`stopActiveRun` の修正 | `pauseState`・`stopAfterRun`・`processToken` の組み合わせごとの可否。`ready` 以外の全項目に操作があること |
| 既知モードと未知画面の開始ダイアログを再現 | `FgaModeDetection.interpret`、`FgaStartDialog.summary` | `detect-mode` の実出力形式（8モード）と失敗出力から見出し・初期モードを確認 |
| 手動指定しても不足条件を飛ばさない | blockers を判別結果から独立させる | 同じ事実で、既知・未知・未実行・手動変更のいずれでも blockers が一致すること。モード別の blockers |
| 停止条件リセット | `FgaRefillPrefs.resetLimits` | 本家と同じ値に戻り、既定値判定が切り替わること |
| ミラーリング状態の分類 | `FgaMirrorStatus.classify` | 8状態の分類 |
| パーティ・手本の事前確認 | `FgaBattleSetup.evaluate` | 未紐付け・catalogなし・未登録・画像なし・揃っている、サーバー別の登録先 |
| 本家ランチャーとの差・Mac専用の準備をガイドに反映 | `docs/macos-fga-setup.md`、README | 文書レビュー |

新しいテストは本番コードに一時的な変異を入れて失敗することを確認する。

## 7. 関連する既存の判断との整合

- `docs/superpowers/specs/2026-12-18-fga-ui-parity-design.md`
  - 3.1「サービス開始は権限・ミラーリング確認後」: 確認結果を Home に常時表示し、入力を伴う開始（開始ダイアログの OK）で止める形で満たす。浮動ボタンの表示だけを行うサービス開始自体は止めない（▶ からの判別も入力を送らない）。
  - 4.1「最小化・非表示では浮動ボタンを隠す」「`hidePlayButton` 時はメニューバーで停止」: 維持し、Home の実行中カードとメニューの一時停止・この周回で停止を足す。
  - 4.2「判別不能時も右上のドロップダウンで手動選択」: 維持し、判別結果と手動選択を表示する。
  - 4.3 の5つのモーダル: 変更しない。一時停止モーダルのボタン条件だけを `farm-status` の値に合わせる。
- `docs/epic2/decisions.tsv`
  - `2026-12-15T13:41:29Z #5`（Rust認識を単独検証に限定）・features 6「重なった画面は操作しない」: 判別は `detect-mode` に任せ、未知画面を周回扱いにしない。
  - `2026-12-15T13:57:48Z #17 #18`（既存予算だけをモニターから再開、重複起動と古いPIDを拒否）・`2026-12-15T15:11:00Z #17`（開始時に設定と履歴を再照合）: 開始・再開の照合は変えない。
- `docs/epic2/monitor-pause.md`: 一時停止・再開・この周回で停止の意味は変えず、GUI の押せる条件をその意味に合わせる。
- `docs/macos-fga-reliability.md` P0「不足権限を一度に明示し、権限がない状態では起動しない」: チェックリストで不足をまとめて出し、開始ダイアログで止める。

既存の判断を変更する箇所はない。

## 8. 実機未検証として残す項目

- iPhoneミラーリングの最小化・別Space・アプリ非表示・切断の実際の分類（AX の応答、`kCGWindowIsOnscreen` の値）と、「iPhoneミラーリングを開く」で最小化から戻るか・Space が切り替わるか。
- 浮動ボタンが見えないときに Home・メニューバーから一時停止・再開・この周回で停止・停止を送った結果。
- 実画面での ▶ の判別（8モード）と未知画面の表示。
- 許可を変えた後にアプリを開き直したときのチェックリスト表示。
- SwiftUI ビューの見た目（この Mac では `@State` を含むファイルをシム経由でしかコンパイルできない）。

## 9. 実装者に任せること

- 各ビューの細かな配置・色・文言の調整（意味を変えない範囲）。
- 事実の再収集の間隔（2秒前後）。
