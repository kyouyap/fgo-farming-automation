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
.venv/bin/python scripts/compare_recognition.py --strict --binary target/debug/recognize \
  --templates .local/templates-karna .local/verify2/{ap-bottom,ap-top,ap-bronze,ap-repeat,ap-party,k-initial,k-cards,k-result,karna-support,ap-silver,ap-three}.png \
  "$SUPPORT_PNG" .local/verify2/k-{np3,np1}.png
.venv/bin/python scripts/compare_recognition.py --strict --binary target/debug/recognize \
  --templates .local/templates-melu .local/verify2/melu-{cards,np3,np1}.png
.venv/bin/python tests/data/verify_ap_rejections.py --binary target/debug/recognize \
  --templates .local/templates-karna .local/verify2
```

[測定表](recognition.tsv) は上からコマンドの入力順。SUPPORT_PNG は等倍のサポート一覧。画像はローカル限定。各1回、Rustはデバッグビルド。初期化の費用や他の処理の影響もあるため速度の優劣は判断できない。

17枚で画面種別と該当する比較項目が一致した。対象はWave・ターン、AP関連の数値、アイテムと確認ボタンの座標、カード画面6枚の色・宝具・選択済み枚数。サポートの人物や礼装、カードの使用不可状態はこの集計に含めない。`--strict` は双方とも判定不能の場合も失敗する。

初回に判定できなかった銅1個・銀1個・銅3個の確認画像が一致した。等倍の銅の確認画面で7か所を個別に隠した画像と、種別・回復後APの矛盾を入れた各1枚では、全9件で unknown となり確認座標を返さなかった。加工にはPillowを使う。Rustの単独認識にはTesseractのengとjpnが必要。実機の入力には接続していない。

## #1、#6〜#10、#17 の部分検証

| 対象 | 検証した動作 | 未確認・残作業 |
| --- | --- | --- |
| #1、#8 | 合成HUDでWave 2・通算3ターン目と曖昧な番号を区別。3 Wave の観測値で通常カード選択と手札変更時の停止 | 別クエストの全画面再生、交代、顔や相性を使うチェイン、後続ターンの途中再開 |
| #6、#7 | 等倍と2倍で完全に写る2行を抽出。Swift側で12候補を表示し、一時保存した顔・冠位礼装の再照合、同名差分と別名重複の区別を両倍率で確認。戦闘画面は候補0 | 自動登録、顔の追跡、別クエストへの自動適用、条件照合の完全なRust化 |
| #9 | 登録した報酬の保存画像、累計での停止、台帳再読込後の重複防止 | 先頭2行以外、未登録の個数表示、実機での敗北判定 |
| #10 | 既存の上限142で保存4枚、上限160で合成入力。別途手動消費の記録ID重複、確定前後、残り予算を一時DBで検証 | 新しい上限の実画面、自然回復待ち、実機の回復処理への統合 |
| #17 | Swift の保存処理から Rust CLI を呼び、研鑽戦Ⅵの設定がバイト単位で一致。不正な設定と上書きを拒否。状態表示と既存台帳の5種類の再開、模擬プロセスの停止、古いPID・二重起動・回復未確定の拒否をRust CLIで確認 | 新版を通常のアプリとして起動しての操作、周回外の制御 |

Swift側を確認するには、次のコマンドをリポジトリ直下で実行する。末尾の検査には完全な2行が見える手元の画像を指定する。

```sh
swiftc -swift-version 5 scripts/monitor/*.swift -o .local/FarmMonitor-test
swiftc -swift-version 5 scripts/monitor/QuestEditor.swift tests/data/QuestFileTest.swift -o .local/test-editor
.local/test-editor "$PWD/target/debug/fgo"
swiftc -swift-version 5 scripts/monitor/SupportImages.swift tests/data/SupportImagesTest.swift -o .local/test-crops
.local/test-crops "$PWD/target/debug/support-crops" "$PWD/.local/upstream" "$IMAGE"
```

## #11〜#16、#18

[周回外の検査](README.md#周回外の消費条件を検査する) は構造化された観測値を使う。入力画像からの判定、操作送信、再起動をまたぐ消費台帳は未接続。モニターの状態取得・制御と事前検査はRustへ移した。実機の認識と環境構築にはPythonが残る。クリーンなMacでの移行は未検証。

## 統合確認

| コマンド | 結果 |
| --- | --- |
| `cargo test --locked --no-fail-fast` | 133件合格。実機の入力許可を必要とする `safe_gestures` 1件は対象外 |
| `FARM_STATUS_BIN="$PWD/target/debug/farm-status" .venv/bin/python -m pytest -q vision/tests scripts/monitor` | 96件合格 |
| `cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings` | 成功 |
| `python3 scripts/fga_audit.py --upstream .local/epic` | 34組、設定112項目、未割当0。Rust実装4組、保存画像3組、実機操作0組 |
