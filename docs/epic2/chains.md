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

ミラーリングでは、既存の `selected-1.png` と `selected-2.png` で選択済みの位置と順番も照合する。枚数が同じでも、押した通常カードまたは宝具の枠が異なる場合は直ちに停止する。次のカードを押す前に、印が見えないか一意に読めない画面が5回続いた場合も停止する。3枚目を送った後は、手札画面が残っても再送しない。日本版の保存画像で宝具2枚の選択、合成画像で通常カードと曖昧な印を確認した。

## ミラーリングの宝具色

宝具色を使うには、編成の手本ディレクトリに `np-3-buster.png` のような画像を置く。ファイル名に前衛の枠番号 `1`、`2`、`3` と色 `arts`、`buster`、`quick` を指定する。既存の `np-3.png` などと同じ 1920×1080 相当の倍率で、宝具カードの色付き部分を切り出す。後続のカード選択の表示が重ならない部分を使う。使用可能な宝具に対して形と色が一致する手本が1色だけある場合、その色を使う。

通常カードの所属照合は現在表示されている宝具の顔を参照する。`shuffle.when: no_np_matching` を使う編成では、前衛の名前と通常カードの顔を登録する。 [シャッフルの手本](shuffle.md)

FGA では色チェインと Mighty チェインの候補に宝具色を含める。Brave チェインは前衛枠を照合する。FGA の宝具色は詳細ダイアログで読み、形態変化などに応じて読み直す。Rust は戦闘手順にダイアログ操作を追加せず、カード画面で確認した宝具色を使う。[チェイン判定の比較元](https://github.com/Fate-Grand-Automata/FGA/tree/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/attack) [宝具色の読み取り](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/ServantTracker.kt)

## 通常カードの並べ替えと Brave チェイン

`rearrange_cards` と `brave_chain` はクエスト、`wave_cards`、`turns`、`if_enemies_remain` で設定できる。初期値は `false` と `none`。ターンや追撃の指定を優先し、省略した項目は Wave、クエストの順に継承する。

```yaml
mirrored: true
wave_cards:
  1:
    rearrange_cards: true
    brave_chain: with_np
    chain_priority: [Buster, Mighty]
turns:
  - wave: 1
    cards_before_np: 1
    actions: [{np: 3}]
    if_enemies_remain:
      max_turns: 1
      rearrange_cards: false
      brave_chain: avoid
```

`rearrange_cards: true` は選んだ通常カードの最後の2枚を入れ替える。下表の A、B、C は選出した通常カードを優先順に並べたもの。自動宝具は使用可能と確認したものを数える。Brave と色チェインの候補を決めた後に並べ替える。

| 攻撃枠 | 並べ替え後の順序 |
|---|---|
| 通常カード3枚 | A → C → B |
| 宝具1枚が先頭 | 宝具 → B → A |
| 宝具1枚の前に通常カード1枚 | B → 宝具 → A |
| 宝具1枚の前に通常カード2枚 | A → B → 宝具 |
| 宝具2枚以上 | YAML に従った宝具と通常カードの順序 |

`brave_chain` を有効にすると、通常カードと宝具を合わせた3枚で前衛の組み合わせを判定する。同じ条件で選べる組み合わせは `chain_priority`、通常カードの優先順で比較する。宝具が2枚以上の場合は `brave_chain` の指定を適用せず、`chain_priority` で比較する。

| 指定 | 選び方 |
|---|---|
| `none` | `chain_priority` と通常カードの優先順に従う |
| `with_np` | 宝具が1枚のとき、同じ前衛の通常カード2枚を確認できれば優先する |
| `always` | 宝具がないときも、同じ前衛の3枚を確認できれば優先する |
| `avoid` | 所属を確認できた組み合わせから、前衛が混ざる3枚を優先する。通常カードを続けて選ぶときは前衛を切り替える組み合わせを優先する |

`brave_chain` の有効化には `mirrored: true` が必要。`with_np` は使用可能な宝具の顔で所属を照合する。`always` と `avoid` は宝具の準備状況に依存しない照合に備え、前衛3枠の名前と通常カードの顔の手本を事前に検査する。設定例の追撃にある `avoid` にも手本が必要。 [名前と通常カードの顔の登録方法](shuffle.md)

Brave チェインを確認できない場合、`with_np` と `always` は通常の優先順に従う。`avoid` では、候補すべての所属を確認し、同じ前衛の組み合わせしか成立しない場合に通常の優先順に従う。所属が不明で回避の成否を確認できない場合は選択前に停止する。選択開始後は、照合に使った未選択カードの所属を再確認する。 [Brave の比較元](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/attack/BraveChainHandler.kt) [回避の比較元](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/attack/AvoidChainHandler.kt)

## FGA に合わせたカード順

クエストに `card_order: fga` を指定すると、ターンや追撃で有効な `chain_priority` に応じて、宝具を含むカード順を FGA に合わせる。指定を省略したクエストには、上記の選び方を適用する。

- `chain_priority` が空のときは、`brave_chain: always` を `with_np` として扱う。最初に押す宝具と所属が一致する通常カードを、1枚だけでも優先する。宝具がなければ通常の優先順に従う。この場合、`always` の指定だけであれば、名前と通常カードの顔の手本は不要。 [設定分岐の比較元](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/Card.kt#L90-L98)
- `chain_priority` が空で、宝具1枚の前に通常カードを1枚押すときは、`with_np` と `always` で `rearrange_cards: true` を使うと優先度の高い通常カードを宝具の後に回す。`none` は選んだ通常カードの順序を保つ。
- `chain_priority` に指定があれば、上記の Brave チェイン判定と並べ替え表を適用する。`avoid` は照合できた所属から、前衛が混ざる組み合わせを選ぶ。
- ミラーリングで `chain_priority` の `Avoid` が成立し、候補の前衛枠を確認できたときは、2色を保ちながら直前と異なる前衛の通常カードを優先する。必要な Brave チェインが成立する場合はそちらを保つ。所属を確認できない手札は、従来の優先順で比較する。この設定では前衛名と通常カードの顔の手本、または INFO の照合設定が必要。 [FGA の色チェイン回避](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/attack/AvoidChainHandler.kt)

使用予定の宝具と通常カードの色を確認してから選ぶ。照合に使った未選択カードの所属が選択中に変わったり、読めなくなったりした場合は停止する。 [チェイン指定を使わない場合の比較元](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/ApplyBraveChains.kt) [チェイン指定を使う場合の比較元](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/attack/AttackPriorityHandler.kt)

`card_order: fga` でチェイン優先が空、`brave_chain: avoid` の場合、並べ替えは所属による順序を一度だけ適用する。例えば優先順の上位3枚の所属が「前衛1、前衛1、前衛2」なら、1枚目、3枚目、2枚目の順。ここでさらに後ろ2枚を入れ替えると同じ前衛が連続するため、通常の並べ替えは行わない。 [固定版の回避処理](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/ApplyBraveChains.kt#L84-L158)

## Macの周回設定から使う（#24）

- 戦闘設定のカード欄は1行が1 Wave。後の行がない場合は最後の行を引き継ぐ。本家v3094のカード／所属／チェインのWaveごとの文字列と、各機能の有効フラグを維持する。各WaveのBraveと並べ替えも独立して編集可能。
- Android JSONのカード項目に型の違う値が入っている場合は、項目名を示して取込を中止する。未指定や既定値を意味する空欄は以前と同様に扱う。シャッフル有効時は実際のWaveにない番号を開始前に拒否する。スキルコマンドが空の場合は、ベースYAMLの手順を使うため、カードのライブプレビューにはWaveや交代を確定表示しない。
- カード優先は `B,A,Q` 等の3色、または `WB,WA,WQ,B,A,Q,RB,RA,RQ` の9組（順序は任意、各種類1回）。9組や弱点条件のシャッフルは編成の弱点／耐性の手本が必要。なければ開始前に停止する。「相性を使わない3色の順に変更」は明示操作で、Waveごとの色の初出順を残す。弱点シャッフルは別途変更／手本登録が必要。
- `Mighty,!Arts,Avoid` の `!` は候補無効。チェイン優先のスイッチONで全候補を無効にした場合でも、FGAのチェイン優先経路を使う。OFFでは、既存のFGA互換ルールのとおり `Always` は宝具あり時として動く。Androidの `Avoid` は旧Mac JSONの `AvoidEnding` と同じ設定として読み、Rustでは `avoid` にする。
- 所属優先は、交代しない前衛のみなら現在位置を使える。交代あり・控え枠の指定は、元の枠の本人を見失わないように編成で登録したactor IDを紐付ける。紐付けなしに現在位置へ置き換えない。実画面で所属が曖昧なときの停止条件は従来どおり。
- GUIで作るYAMLは `card_order: fga` と `wave_cards` を使う。ターン／追撃の明示設定は引き続きWaveより優先。優先順から宝具を含むチェインを決め、必要に応じ通常カードを並べ替え、Skill Makerで指定した宝具前カード・宝具順を適用する。手札変更時は再照合し、シャッフルや3枚目を二度送らない。
- 保存→再読込→実YAML検査は `tests/monitor_offline.sh --native-only`、その生成YAMLから固定手札を選ぶ検証は同スクリプトの通常実行。アプリ起動・画面収録・アクセシビリティ変更・実機タップを行わない。3色のみの指定はMac独自の簡易設定で、Android v3094の9組と同一ではない。
