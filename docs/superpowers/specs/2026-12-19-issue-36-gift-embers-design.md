# Issue #36 プレゼントボックスの種火受取を個数・空き枠つきで使えるようにする（設計）

- 状態：自律判断（人間未レビュー）。Epic #20 の子Issueとして `resolve` の重量経路（high-risk）で作成した。人間の承認は受けていない。
- 対象Issue：https://github.com/kyouyap/fgo-farming-automation/issues/36
- 開始 base：`c481cb1b127404582ae5bf13250ec58dd303187b`（main）
- 経路判定：high-risk。受取確定後の再起動と再送防止（idempotency）、範囲外の品を受け取らないことを扱う。CLI（`panel-action`）とモニターの間の JSON にも項目を足す。

## 目的

プレゼントボックスで金・銀の種火を受け取るとき、承認前に「どの行を何個受け取るか」「受取後に残る空き枠」「対象外の品とその理由」「品目別・合計の上限の残り」を確認できるようにする。本家 FGA のプレボ受取の上限入力（`maxGoldEmberSetSize`・`maxGoldEmberTotalCount`）を Mac 側の設定に反映できないときは、黙って無視せず、足りない設定や手本を開始前に示す。

あわせて、混在一覧・並替・スクロール・金銀それぞれの上限・空き枠不足・承認後に行が変わる場合・受取確認後の再起動を、保存画像相当の合成画像と模擬 MCP で検査する。

## 現状（調査結果）

- 判定と予算：`src/native_vision/panel/gifts.rs` の `choose_gift` が一覧の各行を読み、`src/actions/gifts.rs` の `GiftBudget` で品目・1行の個数・空き枠・合計上限・品目別上限を判定する。チェック欄の行は選択済みの行を再タップしない。選択済みの行と台帳の予約が順序まで一致しないと止まる。
- 連続承認：`src/actions/operation.rs` の `step` は、初回に読んだ受取予定（`gift_plan`）と各回の再計算が一致しないと送信せずに終える。受取ボタンの送信後は結果画面の照合まで「未確定」とし、再起動後は `--check-result` だけを受け付ける。承認値は送信前に無効化され、同じ承認値で再送できない。
- 単体テスト：`src/actions/tests.rs` に品目別上限と空き枠の判定がある。模擬 MCP（`tests/data/panel_mcp.py` の `exercise_checkboxes`）は 2 行の一覧での単一品目と混在の受取、スクロール、件数のずれを検査している。
- 不足：
  1. 承認前の表示は受取予定の行（連続承認のときだけ）と空き枠だけで、受取後の空き枠、対象外の行と理由、品目別の残りが出ない。
  2. 金・銀の品目別上限をすべて使い切った後や、どの品目の最小個数も空き枠に入らないときは、スクロールの検査で「受取対象・空き枠・移動条件が不正です」と止まり、理由が分からない。
  3. 3 行以上の混在一覧、並替、品目別上限の到達、空き枠不足、承認後の行の変化、受取確認後の再起動を、同じ一覧の組み立てで通した模擬検査がない。
  4. モニターの `FgaYamlCompiler.compilePanelYAML` は、プレボ受取で本家の上限を `max_stack:`・`max_total:` で始まる最初の行の置換で反映する。`policy: {...}` のフロー形式では置換されず、本家の入力が黙って無視される。`items` を使う混在設定では、先頭の品目の `max_stack` と全体の `max_total` を書き換えてしまう。さらに、派生ジョブの検証で `panel-action --validate-stdin` に YAML のパスを渡していないため、検証自体が引数エラーで失敗する。

## 対象外

- 実機（iPhone ミラーリング）での受取、日本版のチェック欄・件数・結果画面の表示確認。
- 受取済みの行の識別子を台帳に残し、同じ識別子の行を以後受け取らない仕組み。既存の模擬検査（`batch`）は、受取後に同じ見た目の次の行を受け取る動作を前提にしている。識別子は画面の手本で決まり、同じ見た目の別の行を区別できないため、採らない（比較案 C）。
- 並替で選択済みの行の順序が変わった場合の自動復旧。現在どおり止め、元の並び順に戻れば続行する。
- 抽選の `on_full` に本家の上限を反映すること（本家の抽選モードの入力は「満杯時に受け取るか」だけで、上限の反映先がプレボ受取と異なるため、別Issue候補とする）。
- SwiftUI ビューの大きな変更。表示はロジック側で項目を作り、ビューは並べるだけにする。

## 比較案と採用

### 表示（受取の内訳）をどこで作るか

- 案 A（採用）：Rust の `choose_gift` が判定と同時に内訳（`GiftReview`）を作り、`panel-action` のプレビュー応答に `gift_review` として載せる。モニターは検証して並べるだけ。判定と表示の理由が同じ関数から出るため食い違わない。
- 案 B：モニターが `confirmation` と方針から内訳を再計算する。Swift に予算判定の複製ができ、対象外の行は Rust しか見ていないので表示できない。不採用。

### 受取確認後の再起動で確定済みの行を再送しないこと

- 案 A（採用）：既存の仕組み（送信前の承認値の無効化、未確定の受取は結果照合だけ、チェック済みの行は再タップしない、選択の順序と予約の照合）を保ち、混在一覧での再起動・応答消失・古い承認値の再利用・選択途中の再開を模擬 MCP で固定する。
- 案 C：受取済みの行の識別子を台帳（`Usage`）に保存し、一覧に残っていたら止める。古い画面での行ずれは防げるが、同じ見た目の次の行の受取（既存の `batch` 検査が前提とする動作）を止めてしまう。識別子が手本の一致でしか決まらない現在の設計では誤停止が増えるため不採用。

### 本家の上限入力の反映

- 案 A（採用）：`panel-action` に `--set-gift-limits JSON` を追加する。既存の `--set-skill-goals` と同じく、標準入力の YAML を構文木で書き換え、手本を検証してから YAML を返す。単一品目の設定はその品目の `max_stack`・`max_total` に、`items` の設定は `gold_item` で指定した品目（モニターは `gold_xp` を渡す）の `max_stack`・`max_total` に反映する。品目がない、手本がない、検証に失敗するときは理由を返し、モニターは開始前のゲート（既存のモーダル #5）に出す。
- 案 B：Swift の行置換を改良する。フロー形式やネストした `items` を行単位で正しく書き換えるのは壊れやすく、手本の有無も分からない。不採用。

## 設計

### 1. 受取の内訳（Rust）

`src/actions/gifts.rs` に表示用の型を置く。

```json
"gift_review": {
  "free_slots": 9,
  "planned": [{"row": "r3", "item": "silver_xp", "quantity": 2}],
  "planned_total": 2,
  "remaining_slots": 7,
  "excluded": [
    {"row": "r1", "item": "fou", "quantity": 3, "reason": "受取対象が一致しません"},
    {"row": "r2", "item": "gold_xp", "quantity": 5, "reason": "1行の受取個数が範囲外です"}
  ],
  "unregistered": 0,
  "limits": [
    {"item": "gold_xp", "min_stack": 2, "max_stack": 4, "received": 0, "planned": 0, "max_total": 6},
    {"item": "silver_xp", "min_stack": 1, "max_stack": 5, "received": 0, "planned": 2, "max_total": 5}
  ],
  "total": {"received": 0, "planned": 2, "max_total": 12}
}
```

- `planned` はこの承認で受け取る行（チェック済みの行を含む）。`remaining_slots` は `free_slots - planned_total`。
- `excluded` は読み取れた行のうち受け取らない行。理由は `GiftBudget` の判定文（受取対象が一致しません／1行の受取個数が範囲外です／受取の空き枠が不足しています／数量または累積上限／品目別の累積上限）か、行数上限（一度に受け取る行数の上限です）。
- `unregistered` は品目の手本が一致しない行の数（従来の `Page::unidentified`）。
- `limits` は品目ごとの残り。単一品目の設定では `received` に合計の受取数を入れる。
- `choose_gift` は判定ループの結果からこれを作り、`Page` に持たせる。行の選択・受取・スクロール・一覧末尾のどの結果でも作る。エラーで止まる場合は作らない。
- `operation::step` は初回の読み取り（プレビュー）にだけ `gift_review` を足す。承認値の計算には含めない（同じ画像と台帳から決まる表示用の値のため）。

### 2. 上限・空き枠で受け取れないときの停止理由（Rust）

`choose_gift` で受取予定がなく、一覧の末尾でも空き枠 0 でもないとき、`GiftBudget::has_space()` が偽ならスクロールせずに止め、品目別・合計の受取数と空き枠を含む理由を返す。例：「受け取れる残りの上限または空き枠がありません（gold_xp 6/6、silver_xp 5/5、合計 11/12、空き枠 9）」。末尾の判定と空き枠 0 の判定は従来どおり先に行う。

### 3. 本家の上限入力（Rust CLI とモニター）

- `panel-action <yaml> --set-gift-limits '{"max_stack":2,"max_total":100,"gold_item":"gold_xp"}'`（標準入力に YAML）。
  - `mode: gifts` 以外は「プレゼント受取（mode: gifts）の設定を選んでください」で止める。
  - 単一品目：`policy.max_stack`・`policy.max_total` を置き換える。
  - `items`：`gold_item` の規則の `max_stack`・`max_total` を置き換える。規則がなければ「本家の金種火の上限を反映する items の gold_xp がありません」で止める。
  - 置き換える品目の手本が `gift_list` の行（または `gift` 画面）の `item` に登録されていなければ止める。
  - `serde_yaml_ng` で書き換え、往復で他の値が変わらないことを確かめ、`operation::validate` で手本まで検証してから `{"yaml": ..., "changed": bool, "item": ...}` を返す。
- `FgaYamlCompiler.compilePanelYAML`：プレボ受取では行置換をやめ、`--set-gift-limits` を呼ぶ。失敗時は `missingCalibrationBlock` のゲートで理由を示す。変化がなければベース YAML をそのまま使う。あわせて `--validate-stdin` にベース YAML のパスを渡す（引数不足で検証が必ず失敗していた不具合の修正。全パネルモードに効く）。

### 4. モニターの表示（Swift）

- `PanelResponse.swift`（SwiftUI なし）：`PanelGiftReview` を追加し、プレビュー応答の `gift_review` を任意項目として読む。合計・残り枠・上限の整合と、連続承認の `gift_plan` と `planned` の一致を検証し、合わなければ応答全体を拒否する。表示用の `fields` を作る。
- `PanelWindow.swift`（SwiftUI）：`offer.giftReview?.fields` を `LabeledContent` で並べるだけの変更。環境制約で型検査できないため最小限にする。

### 5. 模擬検査（受入条件の検査）

`tests/data/panel_mcp.py` に `exercise_gift_embers` を追加し、`tests/action_frames.rs` から `mock_panel_actions(Some("gift-embers"))` で呼ぶ。行の識別子・品目・個数・チェック欄・件数・空き枠を小さな画像片で表し、片の組み合わせで 3 行の一覧を作る。模擬 MCP には、画面ごとの遷移表（`transitions`）でタップとスワイプの行き先を決める `gift-` 系の動作を足す。

## 受入条件と実装・テストの対応

| 受入条件 | 実装 | テスト |
|---|---|---|
| 混在（金・銀・対象外の品・未登録の品）を fixture で検査 | 1（内訳）、既存の判定 | `exercise_gift_embers` の混在一覧、`gift_review_lists_planned_excluded_and_remaining`（単体） |
| 並替 | 既存（連続承認の再計算と予約順序の照合） | `exercise_gift_embers` の並替（連続承認が送信前に終わる、プレビューが止まる、元の順に戻ると続行） |
| スクロール | 既存＋2 | `exercise_gift_embers` のスクロール（受取対象がない頁だけ移動、移動後の行は別承認） |
| 金銀それぞれの上限 | 1、2 | `exercise_gift_embers` の金上限到達・銀上限到達・両方到達、単体テスト |
| 空き枠不足 | 1、2 | `exercise_gift_embers` の空き枠不足（一部だけ受取、最小個数も入らない場合の停止） |
| 承認後に行が変わる | 既存 | `exercise_gift_embers`（承認前の変化で送信 0、連続承認中の変化で停止） |
| 受取確認後に再起動しても確定済みの行を再送しない | 既存（案 A） | `exercise_gift_embers` の応答消失・再起動・古い承認値・選択途中の再開 |
| 範囲外の品を受け取らない | 既存＋1 | `exercise_gift_embers`（対象外・範囲外の行をタップしない、チェック済みの範囲外の行で停止） |
| 何を何個受け取るか・残り枠・対象外・結果を表示 | 1、4 | 単体テスト、`PanelSessionTest` の `gift_review` 読み取りと不整合の拒否 |
| 本家の上限入力に対して条件不足を明示 | 3 | `gift_limits_*`（Rust 単体）、`FgaYamlCompilerTest` のプレボ受取 |

## 関連する既存の判断

- `docs/superpowers/specs/2026-12-18-fga-ui-parity-design.md` 4.2 節：GiftBox は `maxGoldEmberSetSize`・`maxGoldEmberTotalCount` をベースパネル YAML の `profile` を保ってパッチする。本設計はパッチの方法を `panel-action` に移し、反映できないときにゲートを出す。パッチする値と保持する範囲は変えない。
- 同 4.2 節の規約 2（派生ジョブの書き出し）と規約 4（`--validate-stdin` での検査）：派生ジョブの YAML は `serde_yaml_ng` の出力になる（コメントと書式は残らない）。規約の手順は変えない。
- `docs/epic2/decisions.tsv`：「消費前に予約を永続化」（2026-12-15T15:06:00Z）、「開始時に設定と履歴を再照合」（同 15:11:00Z）。再起動後の再送防止は、これらの予約と照合に依存する。本設計は判断を変えない。
- `docs/epic2/gift-checkbox.md`・`docs/epic2/gift-mixed-embers.md`：選択済みの行を画面外へ送らない、結果の件数と各行の一致で確定する、応答が途切れたら結果を照合する。本設計は変えない。
- 判断変更：なし。台帳のスキーマと `Usage` の項目は変えない。

## 実機未検証として残す項目

- 日本版のプレゼント一覧での金・銀・その他の品の行の見え方、チェック欄、選択数、空き枠の表示（選択中に空き枠の表示が減るかどうかを含む）。
- 並替・スクロールの実際の操作感と行の位置、受取後の一覧の更新の速さ。
- 結果画面の行の並び順と件数表示。
- 本家の上限入力から作った派生ジョブでの実機受取。

## 自己レビュー

- プレースホルダ：なし。
- 整合：受入条件の各項目に実装かテストを対応させた。採らない案（C）は対象外に理由を書いた。
- 範囲：表示用の値は承認値に含めないため、既存の承認と再照合の安全性は変わらない。停止理由の変更はスクロールの前に止めるだけで、送信を増やさない。CLI の追加は既存の `--set-skill-goals` と同じ形で、既存の引数とは排他にする。
- 曖昧さ：金種火の品目名は `gold_xp`（`docs/epic2/gift-mixed-embers.md` の例）をモニター側で渡す。単一品目の設定では品目名を問わない（従来の置換と同じ範囲）。
