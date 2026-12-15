# カードチェインの設定

`chain_priority` に優先するチェインを順番に並べる。ターンと追撃は Wave の `wave_cards` を上書きする。`chain_priority: []` は Wave のチェイン指定を解除する。通常カードは、指定前衛の順、`card_priority` の色順、左から右の順で比較する。指定したチェインが成立しない場合は、この順で選ぶ。

```yaml
wave_cards:
  1: {chain_priority: [Brave, Mighty, Buster]}
turns:
  - wave: 1
    cards_before_np: 1
    actions: [{np: 3}]
    if_enemies_remain: {max_turns: 1, chain_priority: [Arts, Avoid]}
```

この例では通常カード1枚、右の宝具、通常カード1枚の順に押す。宝具が複数あるときは YAML の順に押す。チェインは、宝具と通常カードを合わせた3枚で判定する。

| 指定 | 選択する3枚 |
|---|---|
| `Brave` | 同じ前衛の3枚。通常カードは所属を照合できたものを使う。宝具の所属は使用可能と確認した宝具枠で決まる |
| `Arts`、`Buster`、`Quick` | 指定した色の3枚 |
| `Mighty` | Arts、Buster、Quick を1枚ずつ |
| `Avoid` | 2色の組み合わせ。色チェインと Mighty チェインを避ける |

`card_owner_priority` があれば、通常カードは指定前衛の中から選ぶ。`Brave` に必要な所属や、色チェイン、`Mighty`、`Avoid` に必要な宝具色が不明な場合は、次の候補を試す。必要枚数を識別できない場合は停止する。選択を始めたら、未選択の通常カードの色、選択に使った所属、選択に使った未選択宝具の色を再確認する。

## ミラーリングの宝具色

宝具色を使うには、編成の手本ディレクトリに `np-3-buster.png` のような画像を置く。ファイル名に前衛の枠番号 `1`、`2`、`3` と色 `arts`、`buster`、`quick` を指定する。既存の `np-3.png` などと同じ 1920×1080 相当の倍率で、宝具カードの色付き部分を切り出す。後続のカード選択の表示が重ならない部分を使う。使用可能な宝具に対して形と色が一致する手本が1色だけある場合、その色を使う。

通常カードの所属照合は現在表示されている宝具の顔を参照する。`shuffle.when: no_np_matching` を使う編成では、前衛の名前と通常カードの顔を登録する。 [シャッフルの手本](shuffle.md)

FGA では色チェインと Mighty チェインの候補に宝具色を含める。Brave チェインは前衛枠を照合する。FGA の宝具色は詳細ダイアログで読み、形態変化などに応じて読み直す。Rust は戦闘手順にダイアログ操作を追加せず、カード画面で確認した宝具色を使う。Rust では YAML の優先順に `Brave` を置く。 [チェイン判定の比較元](https://github.com/Fate-Grand-Automata/FGA/tree/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/attack) [宝具色の読み取り](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/ServantTracker.kt)
