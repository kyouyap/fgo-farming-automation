# Epic #2 の検証記録

2026年12月15日。基準のローカル実装は `f5f20d5`。主に保存画像と一時データを使った。実機ではサポート一覧の読み取りを1回だけ行った。新しい実行経路での出撃、回復、強化、召喚は行っていない。

## #4 画面取得と再生

- `cargo test --locked --test replay --test cli --test mirror` で、保存画面と模擬MCPの両方を検査する。実機とリプレイは `session::drive` と `CheckedIntent::verify_for_send` を共有する。リプレイの台帳は一時ディレクトリに作る。
- [実CLIの検査](../../tests/data/offline_replay.py) で同じサポート一覧を等倍とRetinaで再生し、両方とも (512, 297) pt を得た。前面位置が変わった場合と、送信直前の画像がない場合に予定操作を出さなかった。保存PNG列で Pick、Start、Attack、Bond、Exp、Loot、Repeat、Pick の順になった。この列は途中のカード画面を省略している。
- [模擬MCP](../../tests/data/offline_mcp.py) で Mission Control 復帰後の再取得、移動時の入力保留、接続断での停止を確認した。物理端末への再接続は未検証。
- 取得した868×440の研鑽戦Ⅵ一覧を `inspect` で読み、冠位インドラとカルナを検出。保存した同一PNGを3回並べて `replay` に渡すと、先頭行への Pick(0) が (377, 200) pt に1件だけ出た。これは静止画での予定操作。動いている一覧の安定性は評価できない。

## #5 認識の比較

```sh
cargo build --locked --bins
.venv/bin/python scripts/compare_recognition.py --binary target/debug/recognize \
  --templates .local/templates-karna .local/verify2/{ap-bottom,ap-top,ap-bronze,ap-repeat,ap-party,k-initial,k-cards,k-result,karna-support,ap-silver,ap-three}.png
```

[測定表](recognition.tsv) は上記11枚と今回の一覧1枚について、それぞれ1回実行した記録。入力ファイルはローカル限定。PythonとRustで比較した項目は画面種別、Wave・ターン、AP関連の数値、アイテムと確認ボタンの座標。サポートの人物や礼装、通常カードの色は比較対象外。Rustはデバッグビルドで、測定時には別の処理も動いていた。処理範囲と初期化の費用も違うため速度の優劣は判断できない。

12枚中9枚で比較項目が一致。AP一覧では2種類の在庫と必要数、位置が一致した。銅1個・銀1個・銅3個の確認はRustが unknown を返した。Rust側の単独認識は Tesseract の eng と jpn が必要。画面種別や数値の確認が不足するため、実機の自動入力には接続していない。

## #1、#6〜#10、#17 の部分検証

| 対象 | 検証した動作 | 未確認・残作業 |
| --- | --- | --- |
| #1、#8 | 合成HUDでWave 2・通算3ターン目と曖昧な番号を区別。3 Wave の観測値で通常カード選択と手札変更時の停止 | 別クエストの全画面再生、交代、顔や相性を使うチェイン、後続ターンの途中再開 |
| #6、#7 | 等倍と2倍で完全に写る2行を抽出。Swift側で12候補から選択した1枚だけを一時保存。戦闘画面は候補0 | 自動登録、顔の追跡、別クエストへの自動適用、条件照合の完全なRust化 |
| #9 | 登録した報酬の保存画像、累計での停止、台帳再読込後の重複防止 | 先頭2行以外、未登録の個数表示、実機での敗北判定 |
| #10 | 既存の上限142で保存4枚、上限160で合成入力。別途手動消費の記録ID重複、確定前後、残り予算を一時DBで検証 | 新しい上限の実画面、自然回復待ち、Rust単独での回復確認 |
| #17 | Swift の保存処理から Rust CLI を呼び、研鑽戦Ⅵの設定がバイト単位で一致。不正な設定と上書きを拒否 | 新版を通常のアプリとして起動しての操作、周回外の制御 |

Swift側を確認するには、次のコマンドをリポジトリ直下で実行する。末尾の検査には完全な2行が見える手元の画像を指定する。

```sh
swiftc -swift-version 5 scripts/monitor/*.swift -o .local/FarmMonitor-test
swiftc -swift-version 5 scripts/monitor/QuestEditor.swift tests/data/QuestFileTest.swift -o .local/test-editor
.local/test-editor "$PWD/target/debug/fgo"
swiftc -swift-version 5 scripts/monitor/SupportImages.swift tests/data/SupportImagesTest.swift -o .local/test-crops
.local/test-crops "$PWD/target/debug/support-crops" "$PWD/.local/upstream" "$IMAGE"
```

## #11〜#16、#18

[周回外の検査](README.md#周回外の消費条件を検査する) は構造化された観測値を使う。入力画像からの判定、操作送信、再起動をまたぐ消費台帳は未接続。Pythonと旧GUI起動処理を引き続き使っている。クリーンなMacでの移行は未検証。

## 統合確認

| コマンド | 結果 |
| --- | --- |
| `cargo test --locked --no-fail-fast` | 126件合格。実機の入力許可を必要とする `safe_gestures` 1件は対象外 |
| `.venv/bin/python -m pytest -q vision/tests scripts/monitor/test_status.py` | 78件合格 |
| `cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings` | 成功 |
| `python3 scripts/fga_audit.py --upstream .local/epic` | 34組、設定112項目、未割当0。Rust実装4組、保存画像3組、実機操作0組 |
