# 経験値礼装のベースを選ぶ

概念礼装のベース選択一覧を開いてから実行します。`mode: enhance` で対象の概念礼装IDと `ce_bomb` のレアリティ・作成数上限を指定し、`ce_bomb.select_base: true` を追加します。`pick_materials: true`、`max_pick_materials`、同名素材の予算も必要です。 [固定版FGAの経験値礼装処理](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoCEBomb.kt)

```yaml
policy:
  mode: enhance
  target: {kind: craft_essence, id: example}
  goal: 20
  max_qp: 50000
  pick_materials: true
  max_pick_materials: 2
  ce_bomb: {rarity: 2, max_bases: 1, select_base: true}
  materials: {example: 1, other_ce: 1}
```

- `ce_base_list` の `fields.empty` でベースが未選択であることを照合します。`candidates` の各枠は、固定の `id` と、同じ枠から読める `slot_id`、礼装 `item`、`level`、`rarity`、`protected`、`equipped` を登録します。同じレアリティのレベル1礼装を独立した2枠で確認し、保護も装備もない1枚をベース、もう1枚を同名素材に割り当てます。
- ベースを選んだ画面は `open_ce_materials` として、`base_slot`、`target`、`level`、`rarity`、`selected_total: 0` を照合します。ボタンは素材一覧を開く操作に限ります。
- `material_list` では通常の項目に `base_slot` を、各素材候補には `slot_id`、`level`、`rarity` を追加します。ベースと同じ枠は選択できません。同名素材は決めた別枠でレベル1・同レアリティを再確認してから選びます。
- 強化確認の `selected: !rows` では、各素材枠に `copy: !group` を追加します。グループの `slot_id`、`level`、`rarity` は、その素材が表示される `material_slots` の範囲内の別々の画像領域から読み取ります。素材一覧で記録した個体と一致する場合に確定できます。
- 強化確認の `ce_bomb.base_slot` と `enhance_result.base_slot` でも同じベースを照合します。同名素材のレベル・レアリティは `ce_bomb` の値に加え、消費する行で確認します。枠の位置や品目名から個体を推測することはできません。

ベース選択と素材一覧への移動は、それぞれQPと素材を消費しない1操作です。通信が途切れた場合は `panel-action YAML --check-result` で段階を確定してから再開します。選択後に候補を見失った、ベースが切り替わった、または識別子を読めない場合は停止します。旧台帳に同名素材の個体情報を持たない強化予約が残る場合は、自動確定を保留します。

合成画像と模擬MCPで検証しました。日本版の表示位置と、画面間で同一個体を識別できるかは実機未検証です。識別できる手本を採取できる環境でのみ設定します。
