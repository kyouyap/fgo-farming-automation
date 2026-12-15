# Epic #2 の検証記録

2026年12月15日。基準のローカル実装は `f5f20d5`。主に保存画像と一時データを使った。実機ではサポート一覧の読み取りを1回だけ行った。新しい実行経路での出撃、回復、強化、召喚は行っていない。

## #4 画面取得と再生

- `cargo test --locked --test replay --test cli --test mirror` で、保存画面と模擬MCPの両方を検査する。実機とリプレイは `session::drive` と `CheckedIntent::verify_for_send` を共有する。リプレイの台帳は一時ディレクトリに作る。
- [実CLIの検査](../../tests/data/offline_replay.py) で同じサポート一覧を等倍とRetinaで再生し、両方とも (512, 297) pt を得た。前面位置が変わった場合と、送信直前の画像がない場合に予定操作を出さなかった。保存PNG列で Pick、Start、Attack、Bond、Exp、Loot、Repeat、Pick の順になった。この列は途中のカード画面を省略している。
- [模擬MCP](../../tests/data/offline_mcp.py) で Mission Control 復帰後の再取得、移動時の入力保留、接続断での停止を確認した。物理端末への再接続は未検証。
- 取得した868×440の研鑽戦Ⅵ一覧を `inspect` で読み、冠位インドラとカルナを検出。保存した同一PNGを3回並べて `replay` に渡すと、先頭行への Pick(0) が (377, 200) pt に1件だけ出た。これは静止画での予定操作。動いている一覧の安定性は評価できない。

## #5、#7 周回用の認識経路

`Vision::observe` がRustの専用スレッドで画像を処理する。画面の種類、座標、サポート条件、スキル、マスター操作、カード、AP、リザルトを同じ経路から返す。OCRの推論にはONNX Runtimeを使う。モデルは認識スレッドで再利用し、APの数値は毎回読み直す。

- 研鑽戦Ⅵの保存画像41枚で旧Python版の観測値と比較した。戦闘19、カード6、回復一覧4、回復確認4、不明3、サポート2、編成・連続出撃・勝利各1。全件で一致した。行の位置はゲーム領域の画素単位で丸め、行識別用ハッシュは方式が変わったため有無だけ比較した。
- 一時ディレクトリに必要な資材だけを置き、PATHを存在しない場所にして実行用CLIを検査した。初回にインドラを選ぶ座標 (377, 200)、連続出撃専用のカルナだけなら更新する座標 (574, 108)、銅の回復確認でAP128を得た。通常の台帳は使っていない。
- 回復確認の欠落・矛盾9件はすべて不明で確定座標なし。保存画像では画面の動きや実機の入力タイミングは検証できない。

比較用の画像とJSONLは端末内で管理する。下記の環境変数には手元の各編成のPNGを1枚ずつ指定できる。複数枚なら各オプションの後ろにファイルを並べる。

```sh
.venv/bin/python tests/data/reference_frames.py --karna "$KARNA_PNG" --melu "$MELU_PNG" > .local/oracle.jsonl
FGO_REFERENCE_FRAMES=.local/oracle.jsonl cargo test --locked --test live_vision -- --ignored
```

## #5 初期の単独認識の比較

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

初回に判定できなかった銅1個・銀1個・銅3個の確認画像が一致した。等倍の銅の確認画面で7か所を個別に隠した画像と、種別・回復後APの矛盾を入れた各1枚では、全9件で unknown となり確認座標を返さなかった。加工にはPillowを使う。この初回測定時のTesseract依存は、下記の周回統合時に解消した。

## #1、#6〜#10、#17 の部分検証

| 対象 | 検証した動作 | 未確認・残作業 |
| --- | --- | --- |
| #1、#8 | 合成HUDでWave 2・通算3ターン目と曖昧な番号を区別。3 Wave の観測値で通常カード選択と手札変更時の停止 | 別クエストの全画面再生、交代、顔や相性を使うチェイン、後続ターンの途中再開 |
| #6、#7 | 等倍と2倍で完全に写る2行を抽出。Swift側で12候補を表示し、一時保存した顔・冠位礼装の再照合、同名差分と別名重複の区別を両倍率で確認。戦闘画面は候補0 | 自動登録、顔の追跡、別クエストへの自動適用、未収集のサポート条件の実機検証 |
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

[周回外の検査](README.md#周回外の消費条件を検査する) は構造化された観測値を使う。入力画像からの判定、操作送信、再起動をまたぐ消費台帳は未接続。モニターの状態取得・制御と事前検査はRustへ移した。環境構築と比較テストにはPythonを使う。クリーンなMacでの移行は未検証。

## 統合確認

`f13b3b5` のビルドとテストには `CARGO_TARGET_DIR="$PWD/.local/epic-target"` を使用した。インストール済みのモニターと通常の実行ファイルは更新していない。

| コマンド | 結果 |
| --- | --- |
| `cargo test --locked --no-fail-fast` | 139件合格。保存画像比較は別途実行して合格。実機入力を伴う `safe_gestures` は未実施 |
| `FARM_STATUS_BIN="$CARGO_TARGET_DIR/debug/farm-status" .venv/bin/python -m pytest -q vision/tests scripts/monitor` | 96件合格 |
| `cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings` | 成功 |
| `python3 scripts/fga_audit.py --upstream .local/epic` | 34組、設定112項目、未割当0。Rust実装4組、保存画像3組、実機操作0組 |

## 2026年12月16日の追加検証

- #1、#8 の [3 Wave 再生](../../tests/data/offline_replay.py) はMashの日本版戦闘とカード画面に合成カウンターと選択済みマークを加えた。サポート選択から各Waveの攻撃、通常カード9枚、報酬、次の選択まで19操作、勝利1回。実戦の連続キャプチャは未取得。
- #5〜#7 の [非公開画像テスト](../../tests/live_vision.rs) で従来の41枚の観測値、差し替えたWave・ターンの手本、登録した顔の別クエストでの再利用を確認。別名で二重登録した候補は選べず、実行前に登録画像を変更すると照合に失敗する。実行中の認識は固定した画像を使う。
- #10 は最大AP160の確認画像に相当する観測値で、上限を省略したときの数量と、明示した上限との不一致による停止を確認した。
- #11〜#16 の [消費台帳](../../src/actions/tests.rs) では6モードと箱切替の再起動、同時予約、結果未確認の再送拒否をテストした。中国版の通常・限定召喚を識別して通常の残高と費用を読み、礼装強化画面のQPと費用も確認した。所持枠・強化対象の不足で操作は拒否。受取は合成画像で結果不一致と再照合を確認した。日本版全画面の連続操作は未検証。
- #17 は模擬台帳で選択したYAML、履歴、開始・停止・再開と予算表示を検査した。CLIでは確認後のYAML変更と終了済み履歴を拒否した。実機の初回開始は未検証。
- #18 は `tests/setup.sh` のローカルGitと固定資材の `scripts/prepare.sh --offline` が成功。既存のMac上で検証した。新規環境でのダウンロードと実機運用は未確認。
- 実機の読取専用確認は白いウィンドウで `unknown`。入力は行っていない。実機検証済みの件数には含めない。

### 12月16日 先頭選択と周回外の確認

- 通常画面でスクロール中の一番上の行を誤って選択できた。通常とミラーの両方でスクロールバーと行位置を再確認する。日本版の保存画像で先頭行を選び、バー消去と位置変更では予定入力が0件だった。全体テストはこの時点で168件合格、5件除外。そのうち保存画像を使う4件は別実行で合格した。残る1件は実機ジェスチャー。
- [前衛の顔照合](../../src/native_vision/faces.rs) は保存画像で担当と選択済み宝具を検証した。[交代](../../tests/order_change.rs) は選択の途中、確認、誤った配置を検査した。実機で交代後に別の前衛が入る連続画像は未確認。
- [AP自然回復](ap.md) は日本版の保存画面で現在AP10、上限142、必要AP40の不足を検出した。成功時の遷移は模擬端末のみ。
- [モニター](../../scripts/monitor/Monitor.swift) の再開候補は手本を含めた照合後に表示する。試験用の台帳で予算4から40への設定変更後も、開始時の上限4を表示した。開始時情報がない旧台帳では予算を不明とする。
- [周回外の確認](../../src/actions/operation.rs) は実行用とオフライン用の台帳を分離した。画像が同じ結果を複数のIDで確定することはできない。消費条件8件、画像とCLIの4件が合格。模擬MCPの受取では正常時と応答消失時に各1回、画面変更・ウィンドウ移動・古い承認値では0回送信した。実機入力は0回。
- 次の確認項目は各モードの操作前の選択、結果からの遷移、日本版の実画像、GUIからの操作。単一の確認画面だけでは周回外の各機能を完了にしない。

### 旧Python実行経路の撤去とSwift連携

- `scripts/prepare.py` とクエスト固定の `scripts/lancer_vi.py` を廃止した。旧設定を開いて再開する手順は [README](../../README.md) に記載した。セットアップのSHA不一致、改変拒否、再実行は [シェルテスト](../../tests/setup.sh) で確認した。旧モニターの表示規則はテストの比較用に限定した。
- 監視の停止先は実行ファイル、作業場所、開始時刻、起動別の記録で照合する。停止先の公開前に起動要求が切れた場合は周回台帳を開かない。模擬実行で他のプロセスへの停止要求を拒否した。旧Pythonの比較とモニターのテストを合わせて110件合格。
- `cargo build --locked --bins` の後、[tests/native_runtime.sh](../../tests/native_runtime.sh) は一時フォルダ内でPATHを空にした状態でSwiftの保存処理からRustの設定検査を実行した。研鑽戦Ⅵの例を日本語名で保存・再読込し、原本との一致と上書き拒否を確認した。旧形式の模擬台帳で3勝、予算不明、停止先なしをSwiftの表示モデルで検証し、台帳のバイト列が変わらないことを確認した。オフラインの召喚例も実行した。実際のアプリの画面操作、新規Macへのインストール、実機消費は未検証。

## 2026-12-16　独立レビュー後の再検証

- 696d1f3 を対象にした独立レビューで8件を指摘。予約後の画面変化、不正な結果画像設定、同じ結果画像を返す別の操作を b3c9db1 で検証。GUI起動中の停止と自然回復のみの再開は bbe681d、自然回復の期限は 0a5902e、クラス切替時の古い行は 3d05ab3、再開後の通信リトライ重複は 66f595c。停止時のトークンとPIDは照合を維持。旧台帳では追加前の通信操作を復元できない。
- f3ffc2c で登録経路を共通化。保存したミラー画面とその拡縮を含む9画面でSwiftの切り出し・登録・再照合を検査。1倍・2倍の既存CLI座標を維持し、0.75〜3倍の変換画像で照合。Mash の日本版で顔と冠位礼装が違う行にある場合は選択しない。実機上の倍率変更は未検証。
- cb9922d で Rust 通常テスト197件合格、除外7件中6件を別実行して合格。保存画像の顔・宝具色2件、旧認識との比較を含む live_vision 3件、自然回復1件。残る safe_gestures は実機操作のため未実施。Clippy と整形検査も合格。合成画像の模擬MCPでは残高表示の欠けたFP画面で停止し、残高を加えた画面列で10連2回またはポイント上限による1回終了を確認。受取時の切断・重複・上限と未登録画面も検査。[確認操作](panels.md)
- 9255243 でスキルラベル未配置・改変・破損のテストが合格。再ビルドした fgo に元PNGのバイト列が含まれないことを確認。38194a2 で Swift テスト用エントリの MainActor 指定を修正し、PATHを無効にした tests/native_runtime.sh、モニターの警告エラー扱いビルド、PanelSessionTest、旧認識とモニターの回帰113件が合格。ローカルの既存依存を使っており、新規Macでの検証は残る。
- [対応表](features.tsv) の34組中、行全体のRust実装7、自動テスト7、保存画像4、実機0、完了0。条件付き発動、クラス選択や各周回外モードは一部の条件だけを確認。日本版の実画面、複数画面に分かれた条件の継承、危険表示に基づく敵選択、シャッフル、撤退、通知原文の確認が必要。実機の送信と消費は今回行っていない。
