# チェック欄でプレゼントを受け取る

プレゼント一覧でチェック欄と受取ボタンが別の場合は、`mode: gifts` のポリシーに `select_gifts: true` を設定する。抽選の満杯画面から移動した後に使う場合は `lottery.on_full` の受取ポリシーに同じ項目を設定する。 [固定版FGAのプレゼント受取処理](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoGiftBox.kt)

登録には同じ解像度の手本を使い、座標は対象のミラー表示で採取する。

- `gift_list` の `fields` に `free_slots` と一覧全体の選択行数 `selected_total` を登録する。画面外の選択も含めて0行から設定した上限までを判定できる表示が必要。
- 各 `gift_rows` の `button` は未選択のチェック欄、`checked_button` は同じ座標の選択済みチェック欄。表示中の全行を登録し、各行の識別子、品目、数量も同じ行で照合する。
- 行の外にある有効な受取ボタンを `receive_button` に登録する。一覧を識別する共通ボタン `button` とは別に指定する。
- `gift_result` では受け取った行の `row`、`item`、`quantity` を照合する。

既定では1行ずつ受け取る。同じページの複数行をまとめる場合は次のように設定する。

```yaml
policy:
  mode: gifts
  item: ember
  select_gifts: true
  max_gift_rows: 2
  max_stack: 5
  max_total: 7
```

- `max_gift_rows` は一度に受け取る行数の上限（1〜99）。`max_stack` は1行の個数、`max_total` はジョブ全体の受取個数。先頭から順に、残り予算と空き枠に収まる行を選ぶ。選択済みの行を画面外に送るスクロールは行わない。
- 2行以上の結果には `gift_result.fields.row_count` と `gift_result.fields.rows` を登録する。`row_count` は画面外の行も含めた受取行数の表示を読み取る。`rows` は `!rows` で、各行に `row`、`item`、`quantity` が必要。各項目と各行の画像範囲を分け、件数・見出し・ボタンと重ねない。件数表示と登録順の全行が一致したときに結果を確定する。対応する結果の手本がなければチェック前に止まる。1行だけ受け取るときは従来の3項目を使う。異なる件数に対応する場合は結果画面を区別できる見出しを登録する。
- 単発承認は1行を選ぶか、選択済みの全行を受け取る。連続承認でも、2行の選択と受取には計3操作を数える。行を選ぶごとに送信前に台帳へ記録し、選択中の全行を次の画像と照合する。個数の予算は受取ボタンの送信直前にだけ予約する。
- 応答が途切れたら `panel-action YAML --check-result` で照合する。選択数、順序、品目、数量が異なるときや、画面外の選択があるときは受け取らない。

合成画像と模擬MCPで2個と5個の2行を受け取り、累計7個を確認した。結果の手本が逆順、1行のみ、件数表示がない、証拠画像が重なる場合は送信0回。登録した2行に加えて3行目を示す件数が出た場合は受取結果を保留した。日本版でのチェック状態や結果の表示は未検証。
