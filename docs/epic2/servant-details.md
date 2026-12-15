# 戦闘直前の顔の取得

[固定版の ServantTracker](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/ServantTracker.kt#L184-L225) を参照。
設定があると、各ターンのスキル終了後に前衛を左から確認する。詳細が既に INFO なら
タブの操作を省く。閉じて前衛の照合ができたら次へ進む。顔はプロセスのメモリ内で
その手札に使い、次のターンに再取得する。画像ファイルとして書き出さない。

次はテスト用の配置。実機での詳細の位置とタップ先は未検証。
範囲はカード表示の基準領域（697×392）内の左上、幅、高さ。テンプレートは各編成の
手本フォルダに切り出したPNGを置く。

```yaml
mirrored: true
timing: {servant_details_wait_ms: 700}
servant_details:
  open: [[34,368,82,12],[207,368,82,12],[378,368,82,12]]
  identity: [300,40,82,12]
  close: [595,220,24,24]
  tab: [112,50,25,20]
  info: [112,50,25,20]
  face: [142,150]
```

- `details-open-1.png` から `details-open-3.png` は戦闘中の各前衛を見分けられ、中心のタップで詳細を開く場所に限る。番号は左から1〜3。
- `details-identity-1.png` から `details-identity-3.png` は詳細画面の同じ場所に出る各前衛固有の表示。2人以上に一致した場合は停止する。
- `details-tab.png` は未選択の INFO、`details-info.png` は選択済みの INFO、`details-close.png` は閉じるボタン。
- `face` は23×25の顔画像の左上。通常カードと同じ倍率にする。詳細を開いた後と INFO を選んだ後は既定500ms待つ。0〜5000msを指定でき、他の待機と同じく `wait_percent` がかかる。

オプション省略時は従来の宝具画像または登録した顔の照合を使う。指定した場合に、前衛が交代して
対応する画像がない時は停止する。
保存済みの日本版戦闘・手札と合成した詳細画面を同じRust認識器へ順に渡し、5枚の所属を比較した。

## INFO で宝具色を確認する

任意の `servant_details.np_color` に、INFO の宝具色を示す領域を `[左, 上, 幅, 高さ]` で指定する。
他の印や顔と重ならないようにし、同じ寸法の `details-np-arts.png`、`details-np-buster.png`、
`details-np-quick.png` を登録する。形や模様で区別できる箇所を使う。明度画像で複数の候補が
一致する場合や、確認中に同じ枠の色が変わった場合には停止する。

3人を確認して戦闘画面に戻ると、同じウィンドウとターンの手札で発動可能な枠にだけ色を引き継ぐ。
枠ごとの宝具色の画像も登録した場合は手札でも一致を要求する。顔照合を省略する設定とは併用できない。
日本版の保存した戦闘・手札画像と合成INFOで確認した。実際のINFO、変身前後の色変化は未検証。
