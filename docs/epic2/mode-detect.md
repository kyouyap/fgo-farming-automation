# 保存PNGでモードを判別する

## 周回モニターで確認する

1. **設定** から **保存PNGからモードを判別…** を開きます。
2. 保存PNGと、照合したい周回YAMLまたは周回外YAMLを選びます。種類ごとに複数選べます。サポート画像の登録が目的なら、周回YAMLを選び **サポート一覧では画像登録を提案する** をオンにします。
3. **選んだファイルで判別** を押し、候補のモード、一致した画面とYAML、次に確認する内容を読みます。

判別は画像の読み取りと候補表示までの機能です。

## コマンドラインで確認する

リポジトリ直下から、保存済みの横向きPNGと照合したいYAMLを指定する。

```sh
cargo run --locked --bin detect-mode -- FRAME.png --quest QUEST.yaml --panel PANEL.yaml
```

`--quest` は周回設定、`--panel` は `policy` と `profile` を含む[周回外の設定](panels.md)。どちらか片方だけでも指定できる。比較する設定が複数あれば、各引数を繰り返す。周回は既定で `.local/catalog.json` と登録済みの手本を読む。別の登録先は `--root` で指定する。周回外の手本画像はYAMLの場所を基準に読む。

1件だけ一致したときは、`mode`、`screen`、照合に使った設定ファイルのパス `profile`をJSONで出力する。

```json
{"mode":"friend_points","screen":"friend_points_result","profile":"PANEL.yaml"}
```

候補は `battle`、`friend_points`、`lottery`、`gifts`、`servant_enhance`、`skill_enhance`、`craft_essence_enhance`。周回外はタイトルとボタン、登録した表示項目、設定上の対象を照合する。周回はサポート選択、編成、戦闘、通常のリザルトなど、既存の認識器が特定した画面を使う。

サポート一覧は既定で `battle` を提案する。画像を切り出す目的で `--quest` と `--support-images` を指定すると、サポート一覧に一致した場合だけ `support_image_maker` を提案する。切り出しには `support-crops` を使う。

候補なし、複数の設定との一致、重なった画面、読めない登録項目は、理由を標準エラーに出力して終了する。1回の画面取得で照合する構成はFGAのモード判別と共通する。 [比較元の AutoDetect.kt](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoDetect.kt)

CLIが行うのは画像の読み取りと候補の表示まで。起動や再開に必要な対象・予算の確認は、従来どおり各コマンドで行う。端末や台帳には接続しない。

`cargo test --locked --test detect_mode` は合成PNGで各モードの提案と、未登録画面・重複・不鮮明な登録項目の拒否を確認する。サポート一覧の提案は固定版Mashの保存画像を使って検証する。実機でのモード判別は未検証。

## 模擬ツールで確認する

GUIから渡す引数と候補表示は、模擬ツールを起動するSwiftテストで確認できます。リポジトリのルートで実行します。

```sh
test_dir=$(mktemp -d)
swiftc -swift-version 5 -warnings-as-errors scripts/monitor/ModeDetector.swift tests/data/ModeDetectorTest.swift -o "$test_dir/ModeDetectorTest"
"$test_dir/ModeDetectorTest"
```
