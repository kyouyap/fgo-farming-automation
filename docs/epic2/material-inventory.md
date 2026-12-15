# 素材一覧から複数の素材を選ぶ

サーヴァントまたは概念礼装の強化で、`pick_materials: true` と `max_pick_materials: 2`〜`20` を指定すると、素材一覧で選択済みの内容を照合しながら1件ずつ追加する。上限は1回の強化で選ぶ件数。`max_pick_materials` の省略時は、従来の1件選択を使う。スキル素材は選択対象外。

```yaml
policy:
  mode: enhance
  target: {kind: servant, id: example}
  goal: 30
  max_qp: 50000
  pick_materials: true
  max_pick_materials: 2
  materials: {ember: 10, other_ember: 10}
```

`material_list` には対象・レベル・上限・全体の選択数 `selected_total` と、すべての選択済み枠を登録する。

- `candidates` の各枠に固定の `id` を指定する。`button` と `selected_button` には同じ座標で未選択と選択済みの手本をそれぞれ登録する。品目・在庫・数量・保護・装備は各枠の中で読み取る。
- `selection_done` には素材の選択を確定して次の強化確認画面を開くだけのボタンを登録する。QPや素材を消費するボタンは強化画面側に登録する。
- 強化画面の `selected` と `material_slots` には、素材の一覧と各素材を読める独立した領域を登録する。

素材1件の選択、一覧から強化確認への移動、強化の決定は、それぞれ連続操作の上限に1回として数える。単発承認では、このうち最初に表示した1操作だけを行う。選択の送信前に選択後の一覧を予約し、応答が失われた場合は `--check-result` で同じ素材枠をすべて照合してから再開する。

画面に現在の選択内容での強化見込みが表示される場合は、`material_list.fields` に `projected_level` と `projected_qp` をセットで登録できる。前者は強化後のレベル、後者は選択済み素材全体の消費見込みQP。表示が目標レベル・レベル上限・QP予算に達したら追加を止める。強化確認では、実際のレベルと消費QPを改めて照合する。

強化確認を開いた後に上限超過が判明した場合、`--check-result` またはGUIの結果照合で、対象と選択素材が一致する画面を確認できる。一致した場合は、消費を伴わない画面移動だけを確定する。選択記録と既存の消費は保持し、上限を超える強化の承認は表示しない。

一覧全体の選択数、登録した素材枠、強化前のレベル、保護・装備・数量、QPの条件が合う場合だけ強化する。素材は品目ごとに1枠まで。経験値礼装の作成では同名のレベル1礼装を含める条件を維持し、その1枠分を確保する。一覧内で選択済みの枠を見失うページ移動は行わない。

固定版FGAの素材選択と強化確認の手順を参照した。座標と表示は実機未検証で、合成画像と模擬MCPで検証した。 [AutoServantLevel.kt](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoServantLevel.kt) [AutoCEBomb.kt](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoCEBomb.kt)
