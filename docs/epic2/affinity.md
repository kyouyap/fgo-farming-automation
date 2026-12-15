# 通常カードの相性優先順

`card_priority` に色と相性の9通りを重複なく並べると、先に書いた組を優先する。

```yaml
card_priority: [WB, WA, WQ, B, A, Q, RB, RA, RQ]
wave_cards:
  2:
    card_priority: [WA, A, WB, B, WQ, Q, RA, RB, RQ]
```

| 接頭辞 | カードの表示 |
|---|---|
| `W` | 有利、WEAK |
| なし | 相性表示なし |
| `R` | 不利、RESIST |

`B` は Buster、`A` は Arts、`Q` は Quick。従来の `[Arts, Buster, Quick]` のような3色指定では色だけで比較する。ターンや追撃の指定、`wave_cards` の指定、全体の指定の順で採用する。9区分の指定は、それを採用したターンの通常カードに適用する。

前衛を `card_owner_priority` で指定した場合は、前衛順、`card_priority` 順、画面左から右の順で比較する。チェイン指定が成立する組の中では同じ順を使う。宝具は設定順で選ぶ。 [カードチェインの設定](chains.md)

## 手本を登録する

1. 保存済みカード選択画面から、通常カードの赤い `WEAK` と青い `RESIST` の表示をそれぞれ切り出す。カードの色名、クリティカル表示、人物は切り抜きに含めない。
2. ゲーム領域を 1920×1080 相当に揃えてから切り出す。ミラーリング画像では、補正済みのゲーム領域を基準にする。
3. 編成の手本ディレクトリに `card-affinity-weak.png` と `card-affinity-resist.png` を置く。分岐に別の手本ディレクトリがある場合は、そのディレクトリにも置く。
4. `fgo inspect <設定.yaml> --image <カード画面.png>` で、手札の左から順に表示される `Weak`、`Normal`、`Resist` を元の画面と照合する。相性表示があるカードと、相性表示がないカードを確認する。

9区分を指定すると起動時に両方の手本を検査する。色を読めないカードと使用不能なカードは選択候補から外す。候補の相性が曖昧な場合や、選択予定のカードの相性が途中で変わった場合は停止する。選ぶ通常カードは、予定した最初の宝具を押す前に確定する。送信直前の画面で相性の観測値が変わった場合も停止する。

## 保存画面での検証

`cargo test --locked --lib saved_cards_distinguish_affinity` は、固定版 Mash の `jp_command_morgan.png` に映る有利表示と `jp_command.png` の相性表示なしを読み取る。不利表示と有利・不利が競合するケースは加工した画面で確認する。実機での相性読み取りとタップは未確認。

`cargo test --locked --test affinity` は、同じ手札に対する色順、相性順、前衛指定、チェイン指定の選択結果を比較する。ターンごとの上書きと、相性を確認できないときの停止も検証する。

FGA はカードごとの領域で相性表示を照合し、色と相性の組を優先順に並べる。Rust 版は同じ9区分を使い、各区分を1回ずつ指定する。 [FGA の相性照合](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/CardParser.kt) [FGA の優先順](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/models/CardPriorityPerWave.kt)

## FGA の優先順を使う

[固定版の CardPriorityPerWave](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/models/CardPriorityPerWave.kt) の設定文字列はクエスト直下の `fga_card_priority` に貼り付ける。

```yaml
fga_card_priority: |
  WB, WA, WQ, B, A, Q, RB, RA, RQ
  WA, A, WB, B, WQ, Q, RA, RB, RQ
```

1行目がWave 1、2行目がWave 2以降に適用される。行数は戦術のWave数以内とする。空文字列 `''` でFGAの既定順（例の1行目）を使える。大文字・小文字と通常相性の `XA`、`XB`、`XQ` は同じ意味に変換する。相性の判定用の手本が必要になる。

全体・Wave別の `card_priority` との重複を拒否する。ターンと追撃の個別指定は引き続き優先する。項目を省略した従来のYAMLの順序は変わらない。
