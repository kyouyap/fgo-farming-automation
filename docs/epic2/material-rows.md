# 強化・再臨の素材枠を登録する

強化と再臨の確認画面で複数の素材を扱うときは、`fields.selected: !rows` と同じ順序で、各素材の画面上の範囲を `material_slots` に登録します。座標は `profile.size` で補正した画像の左上から測り、左、上、幅、高さの順に指定します。横並び、縦並び、格子のいずれも同じ形式です。枠の端が接することはできます。

以下は素材が2枠横に並ぶ場合の設定の抜粋です。画像名と座標は使用する保存画像に合わせます。

```yaml
screen: enhance
material_slots:
  - [32, 62, 136, 48]
  - [168, 62, 136, 48]
fields:
  selected_total: !digits [110, 120, 80, 20]
  selected: !rows
    - item: !choices [{image: material-a.png, rect: [36, 66, 32, 28], value: ember}]
      quantity: !digits [72, 85, 16, 14]
      stock: !digits [92, 85, 20, 14]
      protected: !choices [{image: unlocked-a.png, rect: [116, 66, 16, 16], value: false}]
      equipped: !choices [{image: unequipped-a.png, rect: [136, 66, 16, 16], value: false}]
    - item: !choices [{image: material-b.png, rect: [172, 66, 32, 28], value: gem}]
      quantity: !digits [208, 85, 16, 14]
      stock: !digits [228, 85, 20, 14]
      protected: !choices [{image: unlocked-b.png, rect: [252, 66, 16, 16], value: false}]
      equipped: !choices [{image: unequipped-b.png, rect: [272, 66, 16, 16], value: false}]
```

1つの素材について、品目、使用数、在庫、保護状態、装備状態の画像を対応する枠内の別々の範囲で読み取ります。1つの項目に複数の手本を登録する場合は、すべて同じ素材枠内に指定します。選択総数は素材枠の外に登録します。画面上の選択総数と、登録した全素材の使用数の合計が一致した場合にだけ決定に進みます。

素材が1枠の既存設定では `material_slots` を省略できます。その場合も、各項目と選択総数は重ならない範囲を指定します。1枠でも枠内への収まりを検証するには `material_slots` に1件登録します。確認画面の前から進める設定では、`enhance_ready` と `enhance`、または `ascend_ready` と `ascend` の両方で素材枠を別々に登録します。

`panel-action TASK.yaml --validate-stdin < TASK.yaml` で、実機に接続せずに設定と手本を検査できます。枠どうしの重なり、枠外の項目、選択総数や別項目と同じ領域を使う設定は検査時に拒否します。

## 一覧で1枠を選ぶ

`policy.mode: enhance` に `pick_materials: true` を加えると、サーヴァントと
概念礼装で素材一覧から選べる。スキル強化には使わない。既定では選択済みの素材を確認する。
自動選択を有効にしたジョブでは、選択記録のない強化を拒否する。

- `material_list` の共通表示は `target`、`current`、`level_cap`、`selected_total`。
  選択前は総数0を確認する。画面の `button` は一覧表示中の目印。実際のタップ先は候補内のボタン。
- `candidates` は優先順に並べる。各要素に `slot: [x,y,w,h]`、`button`、`fields` が必要。
  候補の欄は `item`、`stock`、`quantity`、`protected`、`equipped`。
  すべての欄とボタンを独立した範囲で登録する。各印は同じ候補の枠内に収める。
  一覧で任意の1枠を選ぶだけのボタンを使う。選択時に消費するボタンは使えない。
- 保護中、装備中、在庫不足、数量が1以外、上限超過、対象外の候補を飛ばす。
  画像や数量が不明なら、他の候補にも触らず止まる。
- 選択直後に `enhance_ready` または `enhance` が見える配置を対象とする。
  送信直前に `usage.staged` に選択予定を予約する。選択後の対象、素材、数量、在庫、レベル、費用、進捗を2枚で照合して確定する。
  通信が途切れたら `--check-result` で照合する。選択が未確定の間は同じ枠も別の枠も押さない。
  選択だけでは素材やQPの消費を記録しない。次の操作で別素材や在庫変更を検出したら拒否する。
- 単発では選択で終了する。連続実行では、選択と強化でそれぞれ1回分を使う。
  複数枠を一度に選択する操作や選択後さらにメニューを経由する配置は未対応。

登録例は `tests/data/panel_mcp.py` の `material_list`。合成した在庫一覧での試験用で、
日本版実機での配置、保護表示、遷移は未検証。
