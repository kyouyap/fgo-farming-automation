# クラスを指定してサポートを探す

`support.class_tab` は省略可能。日本版の通常の10クラス欄を対象とする。指定できる値は `all`、`saber`、`archer`、`lancer`、`rider`、`caster`、`assassin`、`berserker`、`extra`、`mix`。手動選択と併用しない。冠位戦などクラス欄がないクエストでは省略する。

```yaml
support:
  class_tab: caster
  mode: first
  friends_only: true
```

1. 対象のクエストでそのクラスが選択中のPNGと未選択のPNGを用意する。
2. モニターでYAMLを選び、「設定」→「クラスの選択状態を登録…」を開く。PNGを1枚選び、表示した画像での状態を指定して保存する。もう一方も同様に登録する。
3. 手本は編成のテンプレートフォルダ内の `class-tabs/` に96×96のアイコンだけを保存する。既存の手本を上書きしない。別のタブへの登録は使用中の設定の照合値を変更しない。

同じ登録をCLIで行う場合も、YAMLのクラス名に従う。

```sh
target/debug/support-crops selected.png --tab-yaml quest.yaml --tab-state on
target/debug/support-crops other.png --tab-yaml quest.yaml --tab-state off
target/debug/fgo check quest.yaml
```

FGA 972ff4c の SupportScreenLocations のクラス順と日本版のヘッダーを参照した。画面のゲーム領域で指定位置に未選択の手本だけが一致した場合、クラスを一度押す。選択中だけが一致するまで行を選ばない。クラスの絞り込みはサーヴァント、フレンド、礼装などの条件を置き換えない。

日本版の保存PNGのキャスター選択中を照合した。未選択への変化には別クラスの画像を合成した。切り替え中の実機の更新順、クラスごとのアイコン、GUIの操作は未検証。

タブを押す直前の先頭行の顔を12×12階調画像に縮小して保持し、切替後の平均絶対差が12を超えるまで候補を選ばない。選択中表示だけが変わる場合、同じ顔が両方の先頭にある場合は10秒で停止する。保存画像にタブだけの変化を合成したリプレイでは行を選択せず、顔も変えた場合だけ選択に進んだ。閾値は実機未検証。

## 礼装別の優先順位

各 `support.routes[].mlb_ce` に異なる礼装を指定できる。名前はカタログの `ces` に登録し、対応する `ce-ID.png` を用意する。候補が複数ある場合は、同一行の通常装備枠から礼装と最大解放を確認し、条件を満たす分岐のうちYAMLで先に書いたものを使う。報酬枠の礼装は通常装備として扱わない。別名で同じIDを指定した場合や複数の手本が同一欄に合致した場合は停止する。

`confirm_departure: true` と有限の回数を設定した場合、通常一覧でも分岐を使える。フレンド限定にする場合は `friends_only: true` を設定する。従来の確認なしの自動分岐は、ミラーリングでの冠位フレンド限定・全分岐の編成と手順指定・無制限周回という制約を維持する。設定を追加しても実機検証の承認にはならない。

日本版の保存済み冠位一覧で2種類の礼装と最大解放を照合した。画像を重複させた場合と、礼装名または最大解放が不明な場合もテストした。

## 指定クラスに続いてALLを探す

```yaml
support:
  mode: preferred
  class_tab: caster
  also_check_all: true
  swipes_per_update: 3
  max_refreshes: 2
  friends_only: true
```

`also_check_all` は既定でオフ。指定クラスの末尾かスワイプ上限で候補がなければ、更新する前にALLを探す。指定クラスに加え、同じ編成の `class_tab: all` にした登録用の設定でALLの選択・未選択の手本も登録する。その際は `also_check_all` を外す。2つのタブの選択状態が両立し、切替後に先頭の肖像が変わるまで候補を選ばない。肖像が同じままだとタイムアウトで停止する。

`swipes_per_update` はミラーリングの優先検索専用。未指定では末尾まで探し、0では現在の表示範囲を調べる。各タブで別々に数える。スクロールが行き過ぎたときの補正は回数に含めない。一覧更新後は指定クラスから探し直す。更新上限はタブ共通で、既存の出撃台帳で管理する。

[FGAの検索順](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/SupportSelectionLoop.kt) を参照した。模擬観測でタブの不一致、切替遅延、ALL検索、更新後の再検索を確認した。実機の連続表示は未確認。
