# 周回設定の取込・書出（Android FGA・旧YAML）

モニターの **周回設定（Battle Configs）** → **取込 / 書出** で、Android FGA の `.fga`（Battle Config JSON）と旧 `.local/*.yaml` を取り込み、`.fga` を書き出す。形式は [固定版 FGA `972ff4c`](https://github.com/Fate-Grand-Automata/FGA/tree/972ff4c3469a2122da49054bb7210c29f15aa994) の `BattleConfigCore.kt`・`SupportPrefsCore.kt`・`ImportExport.kt` に合わせる。

> **以前の Mac が書き出したファイルの注意**: この版より前の Mac は、Android の編成番号（0 始まり）を 1 始まりのまま読み書きしていた。以前の Mac が書き出した `.fga` や配列ファイルを取り込むと、編成番号が1つ大きく読まれる。以前の Mac に特有の値（`shuffle_cards: NoMatching`、`support_bond_ce_effect: Bonus`、`support_fallback: None`）や、印のない配列ファイルを見つけたときは、確認画面の「要確認」に示す。取込後に編成番号を確かめる。以前の Mac が Android から取り込んだ設定も、編成番号が1つ小さくなっている。

## 取込の流れ

1. ファイルを選ぶと、確認画面に設定ごとの扱いを表示する。この時点では何も保存しない。
2. **キャンセル** を押すと何も変わらない。
3. **取り込む** を押すと、新しい設定として一覧の末尾に追加する。既存の設定、生成済みの周回YAML（`generated/`）、`prefs.json` のサーバー別の選択中設定、実行台帳（`.local/runs.sqlite3`）は変えない。
4. 読めないファイルは理由を示し、ほかのファイルは取り込める。カード関連の値が壊れているファイルは、黙って既定値にせず取込を中止する。

確認画面の区分:

| 区分 | 意味 |
|---|---|
| 要確認 | 以前の Mac が書き出したファイルなど、取込後に確かめてほしい点 |
| 衝突 | 既存または同時に取り込む設定と ID・名前が同じ。処理は下の表のとおり |
| 変換不能 | Mac で表せない値。Mac では既定値などを使い、書出では元の値を戻す |
| 取込対象外 | 旧YAMLのキーのうち、周回設定に取り込まないもの。値を表示する |
| Mac 用の紐付けが必要 | 編成・消費AP・actor ID・手本など、Mac で周回するために足りないもの |
| サーバー | 日本版以外は検証済みの範囲・不足している手本・必要な検証（[サーバーの対応状況](#サーバーの対応状況)） |
| 保存のみ | Mac では使わないが保持し、書出で戻すもの（拡張キー、BetterFGO の区別） |
| ベース YAML から継承 | 旧YAMLを継承元にして、生成時にそのまま使うもの |
| 未設定（既定値を使う） | ファイルにないキー。Android と同じ既定値を使う |
| 対応 | Mac の周回設定で編集できる |

衝突時の処理:

| 衝突 | 処理 |
|---|---|
| 同じ ID（Mac の内部形式 JSON） | 新しい ID で追加する。取込は常に新しい ID を使うため、生成YAMLのパスも既存の実行と重ならない |
| 同じ名前 | 名前を変えずに別の設定として追加する（Android と同じ）。確認画面に「同名の設定」と示す |
| 書出先に同名のファイル | 上書きせず、`名前 (2).fga` のように番号を付ける |
| `prefs.json` を読めない | 既定値で上書きせず、取込を中止する |

## Android FGA のキー

| キー | Mac の項目 | Android の既定値 | 扱い |
|---|---|---|---|
| `autoskill_name` | 設定名 | `"--"` | 対応 |
| `autoskill_cmd` | スキルコマンド | `""` | 対応。Mac の構文で読めないコマンドは開始時に止める |
| `autoskill_notes` | メモ | `""` | 対応 |
| `card_priority` | カード優先順 | `"WB, WA, WQ, B, A, Q, RB, RA, RQ"` | 対応。壊れた値は取込を中止する |
| `auto_skill_rearrange_cards` | カード並べ替え（Wave別） | `""` | 対応。壊れた値は取込を中止する |
| `auto_skill_brave_chains` | ブレイブチェイン（Wave別） | `""` | 対応。壊れた値は取込を中止する |
| `shuffle_cards` | シャッフル | `"None"` | 対応（`NoEffective`・`NoNPMatching`）。以前の Mac が書き出した `NoMatching` も読む |
| `shuffle_cards_wave` | シャッフルの Wave | `3` | 対応。1〜255 以外は取込を中止する |
| `use_servant_priority` | 所属優先を使う | `false` | 対応 |
| `use_servant_priority_per_wave` | 所属優先を使う（Wave別） | `""` | 対応 |
| `servant_priority` | 所属優先 | `"1,2,3,4,5,6"` | 対応 |
| `use_chain_priority` | チェイン優先を使う | `false` | 対応 |
| `use_chain_priority_per_wave` | チェイン優先を使う（Wave別） | `""` | 対応 |
| `chain_priority` | チェイン優先 | `"Mighty,Buster,Arts,Quick,!Avoid"` | 対応 |
| `spam_x` | スキル・宝具の連打 | 6騎とも連打なし | 対応。欠けた項目は既定値で読む。前衛ごとに actor ID の紐付けが必要 |
| `autoskill_party` | 編成番号 | `"-1"`（切り替えない） | 対応。Android は 0 始まり（0〜14）で、Mac では 1〜15 と表示する |
| `battle_config_mat` | 追跡する素材 | `[]` | 対応。素材画像の登録が必要 |
| `battle_config_server` | サーバー | `""`（指定なし） | 対応。`Jp BFGO`・`En BFGO` は同じ地域として読み、BetterFGO の区別は保存のみ |
| `auto_choose_target` | 敵の自動選択 | `false` | 対応 |
| `add_raid_delay` | レイドの待機を足す | `false` | 対応 |
| `raid_delay_seconds` | レイドの待機秒数 | `"3"` | 対応 |
| `support_friend_names_list` | サポート: フレンド名 | `[]` | 対応。サポート画像の登録が必要 |
| `support_pref_servant_list` | サポート: 希望サーヴァント | `[]` | 対応。サポート画像の登録が必要 |
| `support_pref_ce_mlb` | サポート: 礼装の最大解放 | `false` | 対応 |
| `support_pref_ce_list` | サポート: 希望礼装 | `[]` | 対応。サポート画像の登録が必要 |
| `support_friends_only` | サポート: フレンドのみ | `false` | 対応 |
| `support_mode` | サポート: 選択モード | `"Preferred"` | 対応 |
| `support_fallback` | サポート: 代替動作 | `"Manual"` | 対応。Android の `Preferred` は Mac にない（変換不能）。Mac の「停止する」は Android にない（書出で示す） |
| `autoskill_support_class` | サポート: クラス | `"None"` | 対応 |
| `also_check_all` | サポート: ALL タブも確認 | `false` | 対応 |
| `support_max_ascended` | サポート: 最終再臨 | `false` | 対応 |
| `support_skill_max_1` | サポート: スキル1 Lv10 | `false` | 対応 |
| `support_skill_max_2` | サポート: スキル2 Lv10 | `false` | 対応 |
| `support_skill_max_3` | サポート: スキル3 Lv10 | `false` | 対応 |
| `support_grand_servant` | サポート: 冠位 | `false` | 対応 |
| `support_bond_ce_effect` | サポート: 絆礼装の効果 | `"Ignore"` | 対応。Android の `Default` は Mac の「絆/報酬ボーナス」 |
| `support_require_both_normal_and_reward_match` | サポート: 通常と報酬の両方が一致 | `false` | 対応 |

- 上の表にないキー（新しい版の設定など）は拡張キーとして保持し、書出でそのまま戻す（保存のみ）。Fine-Tune に似た名前のキーがあっても、全体の Fine-Tune 設定には反映しない。オブジェクトと null は Android も取り込まない形式のため保存しない。
- 列挙値が不明なとき（`support_mode` など）は Android と同じ既定値を使い、変換不能として示す。書出では元の値を戻す。設定を Mac で変更した場合は Mac の値を書き出す。
- 書出は Mac 用の紐付け（編成・AP・継承YAML・actor ID）と戦利品設定の扱いを含めない。

## 旧YAMLのキー

| 区分 | キー |
|---|---|
| 対応 | `quest`、`server`、`notes`（ブロック形式も読む）、`party_selection`、`card_priority`・`fga_card_priority`、`shuffle`、`auto_choose_target`、`turns`（スキルコマンドで表せる場合）、`support` の `mode`・`fallback`・`class_tab`・`also_check_all`・`fga_preferred` |
| ベース YAML から継承 | `party`、`ap_cost`、`ap_cap`、`flow`、`skill_choice_dialogs`、`command_spell`、`loot`、`mirror_canvas`（Fine-Tune のゲーム領域がカスタムのときは使わない）、スキルコマンドで表せない `turns` |
| 予算（開始時に指定） | `apples`、`runs`、`natural_ap_wait_secs`、`allow_quartz`、`batch_refill`、`initial_refill`。確認画面に、開始ダイアログで同じ予算にする指定を表示する。取込ではサーバー別の AP 回復設定を変えない |
| 取込対象外 | 共通設定・Fine-Tune・Mac のカード設定から生成するキー（`withdraw_on_defeat`、`similarity`、`wave_cards` など）と、Mac の周回設定にないキー。値を表示する |

旧YAMLは小さな YAML 読み取りで読む。アンカーとエイリアス（`&名前`・`*名前`）は展開する。タグ（`!`）、マージキー（`<<`）、2つ目以降の文書（`---` の後）、タブの字下げ、閉じていない括弧、複数行にわたる引用符、読めないエスケープは読まず、行番号と理由を「変換不能」に示す。そこから後のキーは取り込まず、キー名を示す。折り返し（`>`）の中の字下げした行は値が変わることがあるため同じく示す。読めない箇所があるときは、`turns` をスキルコマンドにせず、生成時に旧YAMLの `turns` をそのまま使う。

`turns` に変身・選択式・自動ターゲット・令呪NP・ターン別のカード設定・`if_enemies_remain` などが含まれる場合、スキルコマンドを空にし、生成時に旧YAMLの `turns` をそのまま使う。表せない内容は Wave と行の内容で示す。

## 書出

- **Android FGA 用に書出（1設定1ファイル）**: フォルダを選び、設定ごとに `設定名.fga` を書く。Android の書出と同じ形式で、Android で取り込める。
- **1ファイルに書出（Android 形式の配列・並び順を保持）**: Android 形式の設定を配列にして1ファイルに書く。Mac で取り込むと並び順を保つ。Mac 用の紐付け（編成・AP・継承YAML・actor ID）と戦利品設定の扱いは含まないので、完全なバックアップにはならない。Android はこの形式を取り込めない。
- 1件だけの書出（行のメニュー）は Android 用の `.fga` になる。

## サーバーの対応状況

周回設定の一覧（サーバーの横の表示）、詳細（サーバー欄の下）、取込の確認画面に表示する。選べるサーバーでも、手本が足りない場合は「手本不足」と示し、周回を始められない。手本の置き場所は [画面の言語と手本の切り替え](servers.md) を参照。

| サーバー | 表示 | 検証済みの範囲 | 必要な検証 |
|---|---|---|---|
| JP | 基準 | [検証記録](../verification.md)のとおり | 固定版 Mash の手本がない場合は `scripts/prepare.sh` |
| CN | 一部検証 | 保存画像での戦闘結果（報酬・絆レベルアップ）の判定と、敵6体の配置の共通部分 | 保存画像の `fgo inspect`、AP 回復画面、実機での回復なしの1周 |
| TW | 未検証 | 固定版 Mash の手本の有無だけ（礼装レベルアップ・イベント報酬・絆レベルアップの3件が不足） | 保存画像の `fgo inspect`、不足した画面での停止、実機での1周 |
| EN・KR | 手本不足 / 未検証 | 別の言語の手本を参照しないことを代替画像で検査しただけ | 16種類の手本の登録、保存画像の `fgo inspect`、実機での1周 |

## 検証

- `tests/data/FgaConfigTransferTest.swift`: `tests/data/fga_configs/` の自作 fixture（JP・`Jp BFGO`・EN・`En BFGO`・CN・TW・KR、旧YAML 2件）を取込→保存→書出して元のキーと比べる。変換不能・取込対象外の列挙、名前・ID の衝突、キャンセル、未完了の実行がある状態、設定ハッシュの変更で既存の設定・生成YAML・台帳が変わらないこと、サーバーの対応状況を検査する。
- `tests/config_roundtrip.rs`: 旧YAMLと、Mac が生成したYAMLを Rust の `config::parse` で読み、名前・メモ・サーバー・編成・各ターンの行動・カードの順・サポート・予算・画面の位置設定が同じことを確かめる。
- fixture は固定版のソースから作ったもので、実際の Android 端末で書き出したファイルではない。Mac が書き出した `.fga` を Android で取り込むこと、日本版以外での周回は実機で未検証。
