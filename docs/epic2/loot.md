# 星5礼装と素材の停止条件

戦利品画面で星5礼装を種類横断で数えるには `loot.five_star_ce: true` を設定する。結果一覧の各枠で、礼装の種別ラベルと星5の表示を別々に照合する。台帳の `five_star_ce` に加算する。素材の停止条件には `stop_at_materials` を使い、対象の `items` と、その合計の `total` を指定する。

```yaml
loot:
  five_star_ce: true
  templates:
    dust: [1, 2]
    proof: [1]
  stop_at:
    five_star_ce: 1
  stop_at_materials:
    items: [dust, proof]
    total: 5
  save_png: true
```

この例では星5礼装が1枚、または塵と証の合計が5個に達したところで停止する。いずれも同じ実行の累計で判定する。確認済みの勝利に対し、戦利品を出撃ごとに一度だけ台帳へ記録する。星5礼装として数える枠を `templates` でも数える設定は使わない。

## 手本を登録する

ゲーム領域を1920×1080にそろえ、編成の手本フォルダに以下を置く。画像は普段使う取得経路で保存した戦利品画面から切り出す。

| 手本 | 切り出す箇所 |
| --- | --- |
| `loot-layout.png` | 通常の戦利品画面の見出し。 |
| `loot-footer.png` | 一覧下部の獲得QP合計ラベル。数量は含めない。 |
| `loot-qp.png` | 一覧の左上に表示されるQPアイコン。数量は含めない。 |
| `loot-ce-label.png` | 礼装枠の下端に表示される礼装の種別ラベル。 |
| `loot-ce-stars.png` | 同じ枠の右下に並ぶ5つの星。絵柄はなるべく含めない。透過PNGでは透過領域を除いて照合する。 |
| `loot-<名前>-icon.png` | 数量表示を含まない素材や対象アイテムのアイコン。 |
| `loot-<名前>-quantity-<個数>.png` | 同じアイテムの右下の数量表示。数量ごとに数字が入る範囲を小さく切り出す。1個のときに数量が省略される場合は、そのときの同じ位置を登録する。 |

礼装の手本2枚は `five_star_ce: true` のときに使う。星5礼装、合計素材数、複数ページのいずれかを使う場合、`templates` の全項目についてアイコンと数量の手本を別々に登録する。アイコンに一致して数量が読めないときや、礼装のラベルと星の片方しか一致しないときは手動確認のために停止する。

既定では上から2行が照合範囲。3行目にアイテムがある場合、スクロールバーが見える場合、見出し・フッター・QP枠が一致しない場合は、集計と次の出撃を保留する。複数ページの指定がない個別の `stop_at` は、従来の数量込みの手本を使う。画面が2行に収まらない場合は未集計のまま停止する。画像保存だけの設定で `scroll_pages` がなければ、その時点で見える1画面だけを保存する。

## 戦利品のPNGを保存する

`loot.save_png: true` で保存を有効にする。画像は `.local/loot/<実行ID>/` に所有者だけが読み書きできるファイルとして保存する。

```yaml
loot:
  save_png: true
  png_format: game_area
```

`game_area` は、戦利品の照合に使ったゲーム領域を元の解像度と色で切り出す。ミラーリングに余白がある場合は、登録した `mirror_canvas` の位置と倍率を反映する。省略時の `original` は、確認したウィンドウのPNGをそのまま保存する。手本の登録には [`calibrated`](calibrated-loot.md) を選ぶと、ミラーリングの倍率にかかわらず認識に使った697×392のグレースケール画像を保存できる。いずれの形式も戦利品画面を連続で照合し、出撃とページが台帳に一致した時点で保存する。

固定版FGAの `screenshotDropsUnmodified` はスクリーンショット全体を保存し、無効の場合はゲーム領域を切り出す。ここでは戦利品の記録と同じ認識範囲を使う。日本版の保存PNGとその周囲に余白を合成した等倍・2倍の画像で、切り出し後の位置・寸法・画素を確認した。 [ScreenshotDrops](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/ScreenshotDrops.kt)

## 保存画像での検証

`cargo test --locked --lib native_vision::loot::tests` は固定版Mashの通常戦利品PNGと、星5礼装が1枠だけ写っているJPEGを使う。後者はスクロールバーと3行目が写っているため、星5礼装の特徴を1枠で確認しても元画像の集計は確定しない。加工した同じ画像で、全体が見える場合の集計と、片方の特徴を隠した場合の拒否を確認する。 `cargo test --locked --test loot` は累計による停止と台帳を検証する。実機の戦利品一覧は未検証。

FGAの礼装判定は種別ラベルと星を使い、素材判定は登録したアイコンの出現数を数える。FGAの保存処理はスクロールバーが見えると一覧の末尾も撮影する。 [CEDropsTracker](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/CEDropsTracker.kt) [MaterialsTracker](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/MaterialsTracker.kt) [ScreenshotDrops](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/ScreenshotDrops.kt)

## 複数ページの戦利品

`mirrored: true` では `loot.scroll_pages` を画像保存だけ、または素材1種類の停止条件だけでも指定できる。指定すると全枠を確認する。保存だけでも見出し、フッター、先頭のQPの手本を登録する。素材を数える場合はアイコンと数量の手本を分ける。
1920×1080のゲーム領域で各停止位置の白いつまみの上下端と、完全に見えている
先頭行の上端を登録する。各ページに2行が完全に入り、隣のページと1行重なるようにする。

```yaml
loot:
  five_star_ce: true
  save_png: true
  scroll_pages:
    - {thumb: [131, 704], first_y: 131}
    - {thumb: [155, 728], first_y: 319}
```

この数値は3行用のテスト例。実際の画像で調整する。先頭のQP、見出し、下部ラベル、
つまみの位置と長さ、移動量を検査する。設定外の停止位置、行の欠落、重複行で
絵柄や集計値が一致しない場合は集計前に停止する。途中の台帳には次のページ番号、
前の最終行の照合用データと仮集計を保存する。移動後に中断した場合は次のページから
再開できる。移動できたか不明なときに同じスワイプは再送しない。
全体の累計には末尾の確認時にだけ反映し、重複行は足さない。
画像保存を有効にすると出撃番号に `-page-1` 等を付けて保存する。

固定版Mashの中国版スクロール画像で最初の2行と星5礼装1件を検出し、つまみの分断を拒否した。
以降のページ順、中断後の再開と重複集計の防止は模擬観測で検証する。
日本版のスクロール画像と実機での移動は未確認。

保存前にも台帳の次ページと重複行を照合する。既存の同じ出撃・ページのPNGと
内容が違う場合は上書きせず停止する。戦利品の照合が残っている間は
`--repeat-refill` での再開を拒否し、回復一覧でも確認画面でも操作しない。

日本版の保存画像から2ページ分のテスト画像を構成し、画像保存だけの場合の順序確認、3行目だけにある対象素材の集計、分断されたつまみの拒否を確認した。実機で連続取得したページではない。

## 固定版FGAの素材名から登録候補を探す

ローカルにFGAの固定版 `972ff4c` がある場合、保存した戦利品のゲーム領域から素材アイコンの候補を探せる。対象は16:9のPNG（522×294以上、ミラーリングの切り出しで生じる端数を許容）に写る先頭2行の各7枠。余白やタイトルバーを含む画像は先にゲーム領域を切り出す。

```sh
target/debug/fgo material-candidates loot.png "$FGA/app/src/main/res/drawable"
```

出力は入力PNGのSHA-256と候補の一覧。各候補に素材名、設定キー、行・列（1始まり）、一致度、元画像から切り出した112×96のPNG（`icon_png`、Base64）が入る。個人の画像を含むので出力を公開しない。設定や台帳の書き換え、入力送信は行わない。

識別には [ImageLoader.kt の対応表](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/app/src/main/java/io/github/fate_grand_automata/util/ImageLoader.kt) の97種を使う。各ファイルを固定版のSHA-256で照合し、欠落や変更があれば拒否する。素材名の候補は一致度0.94以上で、同じ枠に別の候補が0.90以上で一致した場合は除外する。候補がないことは素材の獲得数が0だった証拠にはならない。

登録する前に枠と名前を確認する。自動集計では従来の0.98を保つ。例えば `ghost_lantern` の場合は `loot-ghost_lantern-icon.png` に加えて数量の手本、画面の見出しやフッター、停止条件の設定が必要。通常の周回ではFGAのフォルダは不要。


[モニターからも同じ処理を利用できる](material-gui.md)。ミラーリングのゲーム領域は実際の認識と同様に697×392を経由する。幅と高さが正確に16:9の場合は通常画面用の手本として処理する。縮小時の端数や枠の位置によって元画像と実行時の一致度が下がる場合がある。アイコンと数量を分けて照合する集計では、一致度0.94以上0.98未満の手本や、同じ枠での複数候補は集計を保留する。0.94未満の場合には別のアイテムと区別できないので、本番の前に実際の表示倍率で保存した画面で確認する。
