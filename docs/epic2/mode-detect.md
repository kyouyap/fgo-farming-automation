# 保存PNGまたはミラーリング画面でモードを判別する

## 周回モニターで確認する

1. **設定** から **モードを判別…** を開きます。
2. 判別元で **保存PNG** または **iPhoneミラーリング** を選び、照合したい周回YAMLまたは周回外YAMLを選びます。種類ごとに複数選べます。サポート画像の登録が目的なら、周回YAMLを選び **サポート一覧では画像登録を提案する** をオンにします。
3. 保存画像ならPNGを選んで **選んだPNGで判別** を押します。ミラーリングなら **現在の画面を読み取る** を押し、候補のモード、一致した画面とYAML、次に確認する内容を読みます。
4. **サポート画像の登録** が候補なら、結果の **サポート画像を登録…** を押します。一致した周回YAMLで **保存PNGを選ぶ…** または **現在のミラーリング画面を読む** を選びます。表示された行と切り抜きを確認し、登録名を入力して必要な画像だけ **保存** を押します。読み取りを中止するか画面を閉じると、処理中の結果は表示しません。

周回外の判別用YAMLに `job` がない場合は、結果に画面判別用と表示します。**周回外の操作…** で使うには、有効な `job` を設定し、実行用タスクとして検証してください。

端末への操作と自動開始は行いません。ミラーリングは画像を保存せず、2回の取得でウィンドウ、位置、倍率、モード、画面名、一致する設定パスを照合します。対象や残高、設定内容の変更まで保証する機能ではないため、操作前の再確認が必要です。 サポート画像のライブプレビューは、登録画面を開いてから改めて読み取ります。切り抜きはメモリに保持し、選んで保存した画像だけがサーバー別のローカル登録先に入ります。

## コマンドラインで確認する

リポジトリ直下から、横向きの保存PNGか `--live` のいずれかと、照合したいYAMLを指定する。

```sh
cargo run --locked --bin detect-mode -- FRAME.png --quest QUEST.yaml --panel PANEL.yaml
cargo run --locked --bin detect-mode -- --live --quest QUEST.yaml --panel PANEL.yaml
```

`--quest` は周回設定、`--panel` は `policy` と `profile` を含む[周回外の設定](panels.md)。どちらか片方だけでも指定できる。比較する設定が複数あれば、各引数を繰り返す。周回は既定で `.local/catalog.json` と登録済みの手本を読む。保存画像の場合だけ別の登録先を `--root` で指定する。周回外の手本画像はYAMLの場所を基準に読む。

1件だけ一致したときは、`mode`、`screen`、照合に使った設定ファイルのパス `profile`をJSONで出力する。

```json
{"mode":"friend_points","screen":"friend_points_result","profile":"PANEL.yaml"}
```

周回外の判別用YAMLに `job` がない場合は、JSONに `"recognition_only": true` を含めます。

候補は `battle`、`friend_points`、`lottery`、`gifts`、`servant_enhance`、`skill_enhance`、`craft_essence_enhance`。周回外はタイトルとボタン、登録した表示項目、設定上の対象を照合する。周回はサポート選択、編成、戦闘、通常のリザルトなど、既存の認識器が特定した画面を使う。

サポート一覧は既定で `battle` を提案する。画像を切り出す目的で `--quest` と `--support-images` を指定すると、サポート一覧に一致した場合だけ `support_image_maker` を提案する。切り出しには `support-crops` を使う。

候補なし、複数の設定との一致、重なった画面、読めない登録項目は、理由を標準エラーに出力して終了する。全設定を同じ画像で照合する。ミラーリングでは新しい画像でもう一度判別する。 [比較元の AutoDetect.kt](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoDetect.kt)

CLIが行うのは画像の読み取りと候補の表示まで。起動や再開に必要な対象・予算の確認は、従来どおり各コマンドで行う。端末や台帳には接続しない。

`cargo test --locked --test detect_mode` は合成PNGで各モードの提案と、未登録画面・重複・不鮮明な登録項目の拒否を確認する。サポート一覧の提案は固定版Mashの保存画像を使って検証する。実機でのモード判別は未検証。

礼装強化の `ce_bomb.base_ids` は先頭以外の候補も照合する。素材一覧はタイトル、ボタン、対象、選択数、レベルと上限、必要なベース枠を読み、`material_list` として提案する。判別では台帳を開かず、選ぶ素材や次の操作を決めない。実行時には別途、選択済みの個体と過去の素材ページを台帳と照合する。

返還結果に `advance: true` を指定した旧設定は画面を判別できる。判別は台帳を参照しないため、新規操作と再開の可否は実行時に確認する。新規ジョブは拒否し、既存ジョブも返還画面を自動では閉じない。

## 模擬ツールで確認する

GUIから渡す引数と候補表示は、模擬ツールを起動するSwiftテストで確認できます。リポジトリのルートで実行します。

```sh
test_dir=$(mktemp -d)
swiftc -swift-version 5 -warnings-as-errors scripts/monitor/ModeDetector.swift tests/data/ModeDetectorTest.swift -o "$test_dir/ModeDetectorTest"
"$test_dir/ModeDetectorTest"
```
