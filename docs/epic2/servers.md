# 画面の言語と手本の切り替え

周回YAMLの直下に `server: jp`、`server: cn`、`server: tw` のいずれかを指定する。
省略時は従来の日本版。値はログイン中のアカウントや実際のアプリを検出・変更しない。
画面の言語を確認して使う。中国版と台湾版の一連の周回や回復操作は未検証。

| server | 固定版Mashの手本 | 手元の登録先 |
|---|---|---|
| jp | servers/jp/templates | .local |
| cn | servers/cn/templates | .local/servers/cn |
| tw | servers/tw/templates | .local/servers/tw |

各登録先に `catalog.json`、`templates`、`support-library` を置く。言語固有の手本を
読み込めない場合は別の言語を探索しない。共通アイコンにはMashの `shared` を使う。
台湾版の固定資材には礼装レベルアップ、イベント報酬、絆レベルアップの各手本の一部がない。
手本が足りなければ認識できないことがある。実際に対象となる画面を保存PNGで確認する。

- モニターで周回YAMLを選ぶと、サポート画像の登録先も切り替わる。
- `support-crops SCREENSHOT.png --quest QUEST.yaml --profile-library` は同じ設定に基づいて
  登録候補を返す。出力には非公開の画像データが含まれることがある。
- `recognize --server cn --templates FOLDER IMAGE.png` では指定した手本フォルダと
  言語の絆リザルトを使う。クエストの保存画像判定は `fgo inspect QUEST.yaml --image IMAGE.png`。
- 周回外の操作では各タスクに登録した手本で判定する。Androidのパッケージ検出、
  英語版・韓国版の組み込み手本、実行時の自動切り替えには対応していない。
