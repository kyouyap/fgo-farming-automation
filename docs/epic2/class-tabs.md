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
