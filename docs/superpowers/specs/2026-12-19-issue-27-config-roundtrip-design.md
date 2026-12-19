# Issue #27 周回設定の Android JSON・旧YAML往復とサーバー差 設計

- 状態: 自律判断（人間未レビュー）。`resolve-epic` から委譲された重量経路（architectural + high-risk）で、比較案の評価と採用は実装エージェントが行った。人間の承認は受けていない。
- Epic: #20 / Issue: #27 / base: `cb9c5d1`
- 関連する既存設計: `docs/superpowers/specs/2026-12-18-fga-ui-parity-design.md` 3.2節・5.1節・5.2節・5.3節、`docs/superpowers/specs/2026-12-19-issue-25-fine-tune-effective-values-design.md`（Fine-Tune の判断）
- 関連資料: `docs/epic2/servers.md`、`docs/epic2/features.tsv`（クエスト・パーティ選択、設定一覧・取込・書出・サーバー別選択の2行）、`docs/epic2/settings-coverage.tsv`（BattleConfigCore・SupportPrefsCore の各行）
- `docs/epic2/decisions.tsv`: 直接対応する既存行はない（`#6 #17 選択した画像だけを別保存`、`#17 開始時に設定と履歴を再照合` は保存先と開始時の再照合の判断で、本設計はそれを変えない）。本設計の判断を1行追加する。
- 比較元: 固定版 FGA `972ff4c3469a2122da49054bb7210c29f15aa994` の `prefs/.../core/BattleConfigCore.kt`、`SupportPrefsCore.kt`、`PrefMaker.kt`、`prefs/.../ImportExport.kt`（`BattleConfigFile`）、`app/.../battle_config_list/BattleConfigListViewModel.kt`、`scripts/.../enums/*.kt`、`scripts/.../models/SpamConfig.kt`、`scripts/.../modules/PartySelection.kt`

## 1. 目的

Android FGA の `.fga`（Battle Config JSON）と旧 `.local/*.yaml` を Mac の周回設定へ取り込むときに、何が取り込まれ、何が保存だけになり、何が使えないかを取込前に示す。取込は確認後にだけ保存し、元の設定・生成済みYAML・実行ID・台帳を変えない。日本版以外のサーバーは、選べるだけで対応済みとは扱わず、不足する手本と必要な検証を表示する。

## 2. 現状の調査結果（base `cb9c5d1`）

| 項目 | 現状 | 影響 |
|---|---|---|
| `autoskill_party` | Android は 0 始まりの編成番号（`PartySelection.kt` の `partySelectionArray.indices` = 0〜14、未指定 -1）。Mac は数値をそのまま 1〜15 として使う | Android の「編成13」（値12）が Mac では編成12になる。書出は逆にずれる |
| `shuffle_cards` | Android の値は `None` / `NoEffective` / `NoNPMatching`。Mac は `NoMatching` だけを受け付け、書き出す | Android の `NoNPMatching` は取込が中止される。Mac の書出は Android で `None` に戻る |
| `support_bond_ce_effect` | Android の値は `Ignore` / `Default` / `NP`。Mac は `Bonus` を前提にする | Android の `Default` は黙って `Ignore` になる。Mac の書出は Android で `Ignore` に戻る |
| `battle_config_server` | Android は `En` / `En BFGO` / `Jp` / `Jp BFGO` / `Cn` / `Tw` / `Kr` | `Jp BFGO` などは黙ってサーバー未指定になる |
| `spam_x` | Kotlin の `ServantSpamConfig`（未指定の項目は既定値）。Mac は全項目必須で読み、失敗すると黙って既定値 | 読めない値が黙って消える |
| 未知のキー | 黙って捨てる（既存設計 5.2 節「未知キーは安全に無視」） | Android は `sharedPrefs.all` を書き出すので、新しい版のキーが往復で消える |
| 内部形式 JSON の取込 | ファイル内の `id` をそのまま使い、`saveConfig` で上書き保存 | 同じ ID の既存設定を上書きする |
| 取込の流れ | ファイルを選ぶと確認なしで1件ずつ保存。途中で失敗すると前のファイルだけ保存済み | 取消できない。何が欠けたか分からない |
| 複数設定の書出 | JSON 配列1ファイル | Android は配列を読めない（`BattleConfigFile.decode` は JSON オブジェクトのみ） |
| 旧YAMLの取込 | `notes` を読まない。`support.class` を読むが実際のキーは `class_tab`。`- wave:` を行頭に置く書き方（Rust の `import-turns` の出力形式）では turns を読まない。変換できない行動は黙って捨てる。予算（`apples`・`runs`）は読まない | メモと戦術が黙って欠ける |
| サーバー | `FgaGameServer.en` の YAML 値が `na`。Rust は `jp`/`cn`/`tw`/`en`/`kr` だけを受け付ける | 英語版を選ぶと生成YAMLが `fgo check` で必ず拒否される。画面には対応状況の表示がない |

## 3. 対象外・アンチゴール

- 対象外: `FgaYamlCompiler.swift` の変更（兄弟 #36 の PR #45 が変更中）。調査で見つけたサポート設定の生成不備（3.1節）は報告と follow-up に回す。
- 対象外: Home 画面のサーバー選択と開始ダイアログ（兄弟 #26 が変更中）。対応状況は周回設定の一覧・詳細・取込確認に表示する。
- 対象外: Android の全体設定（prefs）の取込、ZIP、Fine-Tune 項目の取込。`.fga` は Battle Config だけを持ち、Fine-Tune は含まない。`.fga` に Fine-Tune に似た未知キーがあっても拡張キーとして保持するだけで、#25 の判断（範囲外は拒否、prefs 移行）に従う全体設定には反映しない。
- 対象外: 旧YAMLの turns のうち `skillCommand` 文法で表せない行動（変身、選択式、自動ターゲット、令呪NP、ターン別のカード設定、`if_enemies_remain` など）の変換。取込時に列挙し、ベースYAMLの継承で使い続ける。
- アンチゴール: 取込が既存の設定・生成YAML・`prefs.json` の選択中設定・`.local/runs.sqlite3` を変えること。
- アンチゴール: 黙って既定値に置き換えること。置き換えた場合は必ず列挙する。
- アンチゴール: 実機での確認を前提にすること。サーバー別の実機確認は「必要な検証」として表示するだけにする。

### 3.1 調査で見つけた範囲外の不備（follow-up）

`FgaYamlCompiler` が優先サポート（Preferred）で出力する `support` は、次の場合に `fgo check` で拒否される。取込とは独立した生成側の問題のため本Issueでは直さない。

- 礼装を指定しない希望サーヴァントだけの設定（`equipped_ces: []` が Rust の条件に合わない）
- `bond_ce_effect: bonus` / `np`（Rust は `normal` だけ）
- `fallback: stop`（Mac 独自の「停止する」。Rust は `first` / `manual` だけ）
- `mlb: true`（Rust は `ce` を要求）

## 4. 比較案

### 案A: Swift の取込・書出を2段階にし、キーごとの記録を残す（採用）

`FgaStore` の Android 読み書きを固定版の型に合わせて直し、読むときにキーごとの記録（対応・未設定・保存のみ・変換不能など）を作る。未知のキーと、Mac で表せない元の値を設定に保持し、書出で戻す。取込は「確認用の一覧を作る（書き込みなし）」と「確定する（新しいIDで追加のみ）」に分ける。旧YAMLの往復は、Swift が生成したYAMLと元のYAMLを Rust の `config::parse` で読み直して比べる。

- 利点: Mac の周回設定は Swift の型（`FgaBattleConfig`）で保存されているので、変換の場所が1か所で済む。確認と確定を分けるだけで、取消と「上書きしない」を構造的に保証できる。Rust の契約を変えない。
- 欠点: Android のキー一覧を Swift に持つ。→ 固定版のキー37件を表にし、既定値・型をテストで照合する。

### 案B: Rust に `fgo fga-import` を追加し、Android JSON から直接YAMLを作る

- 利点: 生成と検証が Rust の型を通る。
- 欠点: Mac は Android JSON を YAML ではなく `FgaBattleConfig` に保存して編集する。Rust 側にもう1つ変換を持つと二重管理になる。取消・上書き防止は Swift の保存処理の問題で、Rust 側では解決しない。不採用。

### 案C: 現行の取込に警告だけを足す

- 欠点: 未知キーの往復（受入条件1）、取消（受入条件2）を満たせない。party のずれも残る。不採用。

採用理由: 受入条件はいずれも Mac の設定ストアの読み書き・保存手順の性質で、案Aはそこに閉じて保証できる。旧YAMLの意味の比較だけは Rust の型で行う（4.6節）。

## 5. 設計

### 5.1 ファイル構成

| ファイル | 責務 |
|---|---|
| `scripts/monitor/FgaModels.swift` | `FgaWireValue`（Android の値の型: 文字列・真偽値・整数・小数・文字列配列）、`FgaBattleConfig.androidExtras`（未知キー）、`androidOriginals`（Mac で表せない元の値）。`FgaGameServer.yamlCode` の `en` 修正 |
| `scripts/monitor/FgaStore.swift` | Android キー表（37件）、読込とキーごとの記録、書出（拡張キー・元の値の復元、Android で表せない Mac の値の列挙、1設定1ファイルの名前付け）、旧YAMLの読込と全キーの分類、予算の読取、上書きしない追加（`addImportedConfigs`） |
| `scripts/monitor/FgaConfigTransfer.swift`（新規・SwiftUI なし） | 取込確認一覧の組み立て、衝突（ID・名前）の処理、紐付け不足の判定、サーバーの対応状況（`FgaServerReadiness`）、表示用の文言 |
| `scripts/monitor/FgaBattleConfigListView.swift` | 取込確認シート（取り込む／キャンセル）、書出の選択、一覧の対応状況バッジ。ロジックは呼ぶだけ |
| `scripts/monitor/FgaBattleConfigDetailView.swift` | サーバー選択の下に対応状況を表示するだけ |

`FgaStore.swift` と `FgaModels.swift` は新規ファイルに依存させない（既存の検査ハーネスが2ファイルだけでコンパイルするため）。

### 5.2 Android の値の対応

| キー | Android の型・既定値 | Mac |
|---|---|---|
| `autoskill_party` | 文字列の整数、0〜14、未指定 -1 | 1〜15（+1）。範囲外は未指定にして変換不能として列挙し、元の値を保持 |
| `shuffle_cards` | `None` / `NoEffective` / `NoNPMatching` | 書出は `NoNPMatching`。取込は以前の Mac の `NoMatching` も受け付ける（書出では直す） |
| `support_bond_ce_effect` | `Ignore` / `Default` / `NP` | `Default` ⇔ Mac の「絆/報酬ボーナス」。以前の Mac の `Bonus` も受け付ける |
| `battle_config_server` | `GameServer.serialize()`、未指定 `""` | `Jp BFGO` などは同じ地域として読み、BetterFGO の区別は保存のみ（書出で元の値を戻す） |
| `spam_x` | `List<ServantSpamConfig>` の JSON 文字列。欠けた項目は既定値 | 欠けた項目は既定値で読む。読めない場合は既定値にして変換不能として列挙し、元の値を保持 |
| `support_mode` / `support_fallback` / `autoskill_support_class` | 列挙名。不明は既定値（Android と同じ） | 不明な値と、Mac で表せない `support_fallback: Preferred` は既定値にして変換不能として列挙し、元の値を保持 |
| カード関連（`card_priority` ほか） | 文字列 | 現行どおり、壊れた値は取込を中止する（黙って既定値にしない） |
| 上記以外の未知キー | Android は保持して書き出す | `androidExtras` に保持し、書出で戻す。オブジェクト・null は Android も取り込まない形式なので保存せず列挙 |

元の値の保持（`androidOriginals`）は「元の値」と「Mac が読んだ結果を書き出した値」の組で持つ。書出時に Mac の値が読んだ時点から変わっていなければ元の値を書き、変わっていれば Mac の値を書く。

### 5.2.1 以前の Mac が書き出したファイル

7節の判断変更1により、以前の Mac が書き出した `.fga` と配列ファイルは編成番号が1つずれる。以前の Mac 特有の値（`shuffle_cards: NoMatching`、`support_bond_ce_effect: Bonus`、`support_fallback: None`）と、印（`fga_mac_array_party_index_from_0`）のない配列ファイルを見つけたら「要確認」として示す。現在の Mac の配列書出には印を付け、取込時に取り除く。

### 5.3 取込の2段階と衝突の処理

1. 確認一覧の作成（`FgaConfigTransfer.preview`）: ファイルを読み、設定ごとに記録・紐付け不足・サーバーの対応状況を作る。ディスクには何も書かない。読めないファイルは失敗として理由を示し、他のファイルは続ける。
2. キャンセル: 一覧を捨てるだけ。
3. 確定（`FgaConfigTransfer.commit` → `FgaStore.addImportedConfigs`）: 取込候補を必ず新しい UUID で追加する。既存ファイルがあれば書かずに ID を振り直す（書き込みは上書き禁止）。`prefs.json` は `battleConfigList` の末尾に追加するだけで、サーバー別の選択中設定は変えない。途中で失敗したら今回作ったファイルだけを消して元に戻す。

衝突時の処理:

| 衝突 | 処理 |
|---|---|
| 内部形式 JSON の ID が既存または同時に取り込む設定と同じ | 新しい ID で追加。既存は変えない。生成YAML（`generated/<id>-<hash>.yaml`）も別名になる |
| 名前が既存または同時に取り込む設定と同じ | 名前は変えずに別の設定として追加（Android と同じ）。一覧に「同名の設定あり」と示す |
| 生成済みYAML・台帳 | 取込は `generated/` と `.local/runs.sqlite3` を読み書きしない |

ID は取込のたびに振り直す。削除済みの設定と同じ ID・同じ内容で取り込み直すと生成YAMLのパスが一致し、未完了の実行に結び付いてしまうため。

### 5.4 旧YAMLのキー分類

旧YAMLの最上位キーと `support` 配下のキーを次に分類して列挙する。

| 分類 | キー |
|---|---|
| 対応（周回設定で編集できる） | `quest`、`server`、`notes`（ブロック形式を含む）、`party_selection`、`card_priority`・`fga_card_priority`、`shuffle`、`turns`（変換できる行動）、`auto_choose_target`、`support.mode`・`fallback`・`class_tab`・`also_check_all`・`fga_preferred` |
| 継承（ベースYAMLから生成時に引き継ぐ） | `party`、`ap_cost`、`ap_cap`、`flow`、`skill_choice_dialogs`、`command_spell`、`loot`、`mirror_canvas`（Fine-Tune のカスタム領域を使う場合を除く） |
| 予算（開始時に指定する） | `apples`、`runs`、`natural_ap_wait_secs`、`allow_quartz`、`batch_refill`、`initial_refill`。旧YAMLの値と、開始ダイアログで同じにする指定を表示する。取込で全体の設定は変えない |
| 取込対象外 | 上記以外（Mac の共通設定から生成するキーを含む）。旧YAMLの値を示す |

turns に `skillCommand` で表せない行動やターン単位の設定が1つでもあれば、`skillCommand` は空にして生成時に旧YAMLの turns をそのまま継承する（一部だけ変換したコマンドで周回すると戦術が欠けるため）。表せない内容は Wave と行の内容で列挙する。

旧YAMLは行単位の読み取りをやめ、ブロック・フロー・引用符（エスケープを含む）・ブロックスカラー・行頭の `- wave:`・アンカーとエイリアスを扱う小さな YAML 読み取り（`FgaYamlParser`、`FgaStore.swift`）で読む。タグ、マージキー、2つ目以降の文書、タブの字下げ、閉じていない括弧、複数行の引用符、読めないエスケープ、64段を超える入れ子は読まずに行番号と理由を示し、そこから後のキーを「読めない箇所の後」として列挙する。読めない箇所が1つでもあれば turns はスキルコマンドにせず継承する（値が黙って変わらないようにするため）。`actions` が配列でないターンも同じく継承する。

### 5.5 サーバーの対応状況

`FgaServerReadiness` は、サーバーごとに「検証済みの範囲」「不足している手本」「必要な検証」を返す。手本の場所は Rust の `GameServer::templates` / `localized` と同じ規則で調べる（日本版・中国版・台湾版は固定版 Mash の `servers/<code>/templates/<path>`、英語版・韓国版は `.local/servers/<code>/templates/server-<code>-<leaf>`）。調べる手本は周回の画面判定に使う16件（`src/native_vision/classic.rs` の `local_assets` と `docs/epic2/servers.md` の一覧）。

| サーバー | 表示 | 検証済みの範囲 |
|---|---|---|
| JP | 基準 | 既存の検証記録（`docs/verification.md`） |
| CN | 一部のみ検証済み | 保存画像での戦闘結果の判定（報酬・絆レベルアップ）と敵6体配置の共通部分 |
| TW | 未検証・手本不足 | 固定版 Mash の手本の有無だけ（3件不足） |
| EN / KR | 手本の登録が必要・未検証 | 別言語の手本を参照しないことを代替画像で検査しただけ |

### 5.6 往復の比較方法

- Android: 固定版の形式で自作した `.fga`（JP・`Jp BFGO`・EN・`En BFGO`・CN・TW・KR、日本語名・複数行メモ・戦術・拡張キーを含む）を取込→内部ストアへ保存→読み直し→書出し、元のキーごとに比べる。元にないキーは Android の既定値と一致すること、元にあるキーは値が一致することを確かめる。異なるのは取込時に列挙したキーだけであること。
- 旧YAML: 取込→生成（`FgaYamlCompiler`、`fgo` を使用）し、Swift は生成YAMLを `FGA_TEST_LEGACY_ROUNDTRIP_DIR` に書く。メモは `fgo notes` の出力どうしでも比べる。Rust の `tests/config_roundtrip.rs` が元と生成を `config::parse` で読み、名前・メモ・サーバー・編成・各ターンの行動・カードの順・サポート・予算・継承ブロックを比べる。環境変数がない場合はコミット済みの生成例で同じ比較を行う。

## 6. 受入条件と実装・テストの対応

| 受入条件 | 実装 | テスト |
|---|---|---|
| 複数サーバーの fixture と旧YAMLで日本語・メモ・並び順・戦術・予算・拡張キーを往復比較 | 5.2・5.4・5.6 | `FgaConfigTransferTest.androidFixturesRoundTrip`・`legacyYamlRoundTrip`、`FgaStoreTest.androidWireMatchesUpstream`、`tests/config_roundtrip.rs` |
| 変換不能／欠落はインポート時に列挙 | 5.2・5.4、取込確認シート | `FgaConfigTransferTest.reportsListEveryLoss` |
| 名前重複、取込キャンセル、旧実行中、設定ハッシュ変更で元設定・実行ID・台帳を上書きしない | 5.3 | `FgaConfigTransferTest.importNeverOverwrites` |
| 動かせないサーバーを対応済みにせず、不足手本と必要検証を表示 | 5.5、一覧・詳細・取込確認の表示、`yamlCode` 修正 | `FgaConfigTransferTest.serverReadiness`（英語版の生成YAMLが `fgo check` を通ることを含む） |

利用者向けの説明は `docs/epic2/config-transfer.md`（キー表・衝突時の処理・旧YAMLの分類・サーバーの対応状況）に置き、キー表とコードのキー一覧の一致を `FgaConfigTransferTest.docsListEveryKey` で検査する。

## 7. 判断変更（人間承認待ち）

1. `fga-ui-parity-design.md` 5.2節は `autoskill_party` を「`"-1"` または `"1"`〜`"15"`」としていた。固定版 `972ff4c` の `PartySelection.kt` は 0 始まり（0〜14）なので、書式の上では 0 始まりで読み書きし、Mac の内部値は 1〜15 のままにする。この変更前に Mac で取り込んだ・書き出した Android 設定は編成番号が1つずれている（自動では直せない）。
2. 同5.2節の「未知キーは安全に無視」を、「拡張キーとして保持し、書出で戻す（Mac では使わない）」に変える。Android 自身が未知キーを保持して書き出すため。

## 8. 実機未検証として残すもの

- 実際の Android FGA で、Mac が書き出した `.fga`（1設定1ファイル）を取り込めること。fixture は固定版のソースから作った自作のもので、実際の Android 端末の書出は使っていない。
- 中国版・台湾版・英語版・韓国版での一連の周回。対応状況の「必要な検証」に表示する。
- 取込確認シートの表示（SwiftUI）は、Command Line Tools だけの環境ではシム経由の全体コンパイルでしか確かめられない。
