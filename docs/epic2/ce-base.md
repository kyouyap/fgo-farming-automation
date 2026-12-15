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

## 複数の候補から順に作る

`ce_bomb.base_ids` に、使用を許可したIDを優先順に1〜20件指定できます。先頭は `target.id` と一致させ、全IDに同名素材の予算を設定します。レアリティは全候補に共通です。

```yaml
policy:
  mode: enhance
  target: {kind: craft_essence, id: first}
  goal: 20
  max_qp: 50000
  pick_materials: true
  max_pick_materials: 2
  ce_bomb: {rarity: 2, max_bases: 2, select_base: true, base_ids: [first, second]}
  materials: {first: 1, second: 1, other_ce: 2}
```

登録した一覧で同名、同じレアリティ、Lv.1の2枠を確認でき、予算が残っている最初の候補を選びます。その組の同名素材を1枚使います。ほかの候補IDはその強化の素材から除外します。強化を予約した組のベース枠と同名素材枠は、同じジョブの次の組では再使用しません。枠の識別子は一覧が変わっても同じ個体を指す必要があります。各候補について、選択後の画面、素材一覧、強化確認、強化結果の手本を用意します。

連続処理中、照合した `enhance_result` に `advance: true` があり、作成数・QP・同名素材の予算が残っている場合は、その画面の登録ボタンを1回押します。次の候補を選ぶのは、同じ位置で登録済みのベース一覧が連続して見え、別の組と予算を確認できた場合です。復帰先を確認できない場合は確定済みの結果を保持して停止します。単発の承認では結果画面に留まります。結果を手動照合した後に再開する場合は、一覧を開いて新しい承認を行います。

実行回数の上限にはベース選択、素材一覧への移動、素材の選択、強化確認への移動、強化決定を含みます。結果画面を閉じる操作は、直前の強化結果に付随します。合成画面と模擬MCPで別の候補への連続移行、復帰先の不一致、応答中断後の照合を検証しました。日本版で一覧に戻る経路が複数画面にまたがる場合は、途中の画面で追加操作をせず停止します。

## 同名素材が別のページにある場合

「ベースの自動選択」を有効にした状態で、素材一覧を最大20ページまで1からの連番で登録します。末尾以外の各ページに次のページを開くボタンを登録します。戻る操作を使うなら2ページ目以降の全ページに `previous_button` も登録します。

```yaml
    material_page:
      number: 2
      previous_button: {image: material-page-2.png, rect: [220, 40, 34, 20]}
```

ページごとに別の見出しを使い、個体IDはページ間で重複させません。各ページでベース枠、レベル、選択総数を照合します。同名素材を選ぶまで先へ進み、照合済みの同名素材を選んだ後に許可された追加素材を選びます。最後のページまで進み、まだ素材を追加できる場合は、登録した戻るボタンで1ページずつ戻れます。戻り始めた後は逆向きの移動を続けます。

ページの移動には毎回承認が必要です。移動中に応答が途切れた場合は、移動先と選択の照合だけを再開します。強化確認で、別ページから引き継いだ素材も個体ID・レベル・レアリティを再照合します。合成画像と模擬MCPで同名素材が前後どちらのページにある場合も検証しました。日本版のページ表示と個体識別は実機未検証です。
