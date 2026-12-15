# 金・銀の経験値カードをまとめて受け取る

チェック式の受取で、品目ごとに1行の個数と受取上限を指定できます。金・銀を同じ画面で識別できる手本を登録し、`items` の名前を各行の `fields.item` が返す名前に合わせます。

```yaml
policy:
  mode: gifts
  select_gifts: true
  max_gift_rows: 6
  max_total: 30
  items:
    - item: gold_xp
      min_stack: 3
      max_stack: 10
      max_total: 20
    - item: silver_xp
      max_stack: 5
```

この受取ジョブでは、3〜10個入りの金の行と1〜5個入りの銀の行を、1回につき最大6行選びます。同じジョブ内で金は20個まで、金銀の合計は30個までです。品目の `min_stack` を省くと1個、品目の `max_total` を省くと共通の残り上限が適用されます。従来の単一品目の指定は `item` と `max_stack` をそのまま使います。`items` を使うときは、この二つの直下のキーを省きます。抽選箱が満杯になった後の受取にも、同じ設定を `on_full` 内に置けます。

一覧の表示順に、品目と個数を照合できた行を選びます。画面の空き枠は、その回に選ぶ金銀の合計で消費します。空き枠、品目別上限、共通上限のいずれかを超える行は選びません。FGA は金の個数を読み取り、金と銀の行を選びます。この実装では銀も個数を読み取り、上限内に収まることをチェック操作の前に確認します。 [固定版FGAのAutoGiftBox](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoGiftBox.kt)

一括承認には、対象の行・品目・個数が `gift_plan` として表示されます。選択済みの行を画面外へ送る操作は行いません。複数行を受け取る場合は、結果画面の件数と、各行の品目・個数・識別子が承認内容に一致したときに確定します。途中で応答が途切れても、再実行で受取を送り直さず結果を照合します。確定した品目別合計は台帳の `received_items` に残り、再開後も同じ上限を使います。 [行・件数・受取結果の手本登録](gift-checkbox.md)
