# FGA の Rust 移植

[比較元の FGA](https://github.com/Fate-Grand-Automata/FGA/tree/972ff4c3469a2122da49054bb7210c29f15aa994) と [Epic #2](https://github.com/kyouyap/fgo-farming-automation/issues/2) を基準にする。

[全子Issueの受け入れ条件](acceptance.md) を基準に進める。[Issue別の検証範囲と残作業](issue-status.md) を参照。

[機能対応表](features.tsv) は利用者が検証できる単位で操作を34組にまとめた。上流の8モードを含む。source は比較元からの相対パス、existing は移植前の部分実装、gap は残作業、check は確認する挙動を示す。issue は子 Issue 番号。各行で正常系と拒否条件を確認し、rust、frames、device にそれぞれ Rust 実装、保存画面、実機の証跡ファイルを記入する。work は部分実装、tests は行全体の自動テスト、done は最終監査の証跡。未達は `-` とする。部分実装、合成した観測値、移植前の実機ログだけでは行全体を完了にしない。

[上流ファイル一覧](source-map.tsv) は固定版の app・scripts・libautomata・prefs の本番 Kotlin 全346ファイルを、それぞれ主な担当機能に結び付ける。behavior は利用者に見える動作、platform はOS固有処理、plumbing は内部の共通処理や型を表す。複数機能に関係する場合も主な1件だけを載せる。割り当ては移植や検証の完了を意味しない。

[設定一覧](settings.tsv) は prefs の各 Core が公開する設定と担当 Issue を列挙する。端末固有の root、Shizuku は Mac の画面取得と権限に、画面上の実行ボタンはモニターの操作に置き換える。石などの消費設定は既定で許可しない。

[検証結果と未完了項目](results.md) に、比較対象、手順、実機で確認した範囲を記録した。

## 設定ごとの対応状況

[設定対応表](settings-coverage.tsv) は [設定一覧](settings.tsv) の113件を、固定版FGAとRust・Swiftのソースで照合した記録。初回の照合対象は `c6f3655`。その後の実装差分は [検証記録](results.md) の各時点で更新した。表の `evidence` は根拠となる実装や既存の検証記録で、この照合ではビルド、端末、台帳を操作していない。

| status | 判定 |
|---|---|
| `matched` | 設定の主用途に対応する。既定値と運用範囲の違いは右欄に記載した |
| `partial` | 一部の条件または操作だけに対応する |
| `platform` | Android固有の仕組みをMacの経路に置き換えた |
| `missing` | 設定の主用途を満たす経路がない |
| `restricted` | 対応サーバー・消費手段を制限している |

`python3 scripts/check_settings_coverage.py` で、元一覧との差分、重複、担当Issue、状態値、根拠ファイルの存在を確認できる。判定内容と実機動作は別途確認する。

## 設定と検証の入口

- [周回設定の取込・書出](config-transfer.md)（Android FGA の `.fga`・旧YAML、サーバーの対応状況）
- [保存PNGのモード判別](mode-detect.md)、[診断画像](diagnostic-frames.md)、[礼装・素材の集計](loot.md)

- [画面の余白](canvas.md)、サポートの[礼装候補](ce-options.md)、[絆効果](bond-ce-effect.md)、[前衛の顔](servant-details.md)、[クラス絞り込み](class-tabs.md)と[画像登録](template-editor.md)
- 戦闘の[敵指定](auto-target.md)、[自動発動](auto-casts.md)、[相性](affinity.md)、[チェイン](chains.md)、[シャッフル](shuffle.md)
- [結果と撤退](flow.md)、[AP回復](ap.md)、[周回後の停止](stop-after.md)、[待機設定](timing.md)
- [周回外のGUI](panel-gui.md)、[確認画面と台帳](panels.md)、[素材欄の範囲](material-rows.md)、[回帰試験](panel-regression.md)、[更新通知](updates.md)
- [性能計測](performance.md)、[配布条件](notices.md)

## 照合方法

リポジトリ直下で実行する。開発用の集計に Python 標準ライブラリを使う。引数なしでも段階別の件数と未割当を表示できる。

`--upstream` を使うと、固定版の app、scripts、prefs、libautomata の `src/main` にあるKotlin全346ファイルを検査する。相対パス順に、パスのUTF-8、NUL、ファイル内容のSHA-256のバイナリ値を連結してSHA-256を計算する。ファイルの追加・削除・内容変更、対象外の参照先があれば停止する。画像とモデルの確認は第三者通知の検査で行う。

```sh
mkdir -p .local/fga-ref
gh api repos/Fate-Grand-Automata/FGA/tarball/972ff4c3469a2122da49054bb7210c29f15aa994 |
  tar -xz -C .local/fga-ref --strip-components 1 --include='*.kt' --include='*/LICENSE'
python3 scripts/fga_audit.py --details --upstream .local/fga-ref
cargo test --test replay --test fallback --test journal
python3 scripts/fga_audit.py --log .local/verify2/vi.log --run 49 | diff - docs/epic2/baseline.txt
```

[変更前の記録](baseline.txt) は既存の研鑽戦Ⅵログの「49周」表示中に確認と送信が完了した22操作を順に示す。ミリ秒単位で中央値752、範囲554から2685。途中で画面位置とマスタースキル状態の不一致で2回停止した。停止や演出待ちの時間は中央値に含めない。これは複数回の起動にまたがる履歴で、速度改善の判定には使わない。元ログを持たない環境では最後のコマンドを省き、保存済みの記録を参照する。replay テストは戦闘の観測値と Mash のリザルト画像を組み合わせて2周分の分岐を確認する。

## 第三者通知

[第三者通知](../../THIRD_PARTY_NOTICES.md) と [依存関係・素材の監査](notices.md) に、固定版の出典、PP-OCRv6 の照合方法、配布前の未確認項目を記録した。

[判断と証跡](decisions.tsv)

## 複数 Wave の登録

各編成の手本ディレクトリに、戦闘 HUD の Wave 表示を分母ごと切り出した `preview-wave-1.png`、`preview-wave-2.png` などを置く。既存の 868×440 補正なら左上 (621,44) から幅35、高さ15が目安。1/1 と 1/3 は別の手本を使う。設定した全 Wave の手本を起動時に検査する。複数の数字に一致する画面では操作しない。

サポートごとの `routes[].actions` は初手を置き換える。2ターン目以降は編成ごとに登録した画像と共通の `turns` を使う。ターン数は戦闘開始からの通算。演出を短縮する場合は該当ターンの `preview-turn-N.png` も置く。画像がなければ演出の終了を待つ。途中再開は引き続き初手の確認が取れた場合に限る。

## 通常カードの優先順

[3 Wave の設定例](../../examples/multiwave.yaml) では、各ターンの `card_priority` で全体設定を上書きする。`chain_priority` は先頭から、成立する組を優先する。Arts、Buster、Quick は同色3枚、Mighty は3色、Avoid は2色を選ぶ。成立しなければ通常の色順を使う。例の手札が Arts 3枚、Buster 1枚、Quick 1枚の順なら、タップする列は順に 1・2・3、4・1・5、5・1・2 になる。

チェイン指定時は最初に3枚を確定し、選択に使ったカードの情報が変われば停止する。Brave と宝具を含む組み合わせは [カードチェインの設定](chains.md) を参照する。

`wave_cards` を使うとWave内の既定値をまとめて指定できる。ターン・追撃に書いた値、Waveの値、全体の値の順に使う。宝具を含むターンの `cards_before_np: 1` は通常カードを1枚選んでから宝具を指定順に押す。通常カードと宝具は合計3枚まで。`chain_priority: []` で Wave のチェイン指定を解除する。

色と相性を組み合わせる場合は [通常カードの相性優先順](affinity.md) を参照する。

## 周回外の消費条件を検査する

```sh
cargo run --locked --bin review-actions -- examples/review-actions.yaml
cargo test --locked --lib actions::tests
cargo test --locked --test action_frames
```

`review-actions` は記録された観測値を入力にして、消費条件と累計を再計算する。実機入力と画像認識は行わない。例の正常時は10回分、2000ポイントを報告する。実際のゲーム内残高とは独立したテストデータである。

- `policy.mode` は `friend_points`、`lottery`、`gifts`、`enhance`、`skill_upgrade` のいずれか。強化対象は `servant`、`skill`、`craft_essence`。各モードの入力例は [テスト](../../src/bin/review-actions.rs) にある。
- `before` と `recheck` は操作前と送信直前の観測値。画面種別・数量・残高・対象の不一致で停止する。BOXの切り替えは既定で空の箱に限る。強化素材は種類ごとに合算した数量を渡す。
- `receipt` は一連の記録で操作を識別する。同じ確定記録は一度だけ数える。結果が不明な操作は `confirmed: false` とし、そこで検査を停止する。途中からの差分だけを渡すと過去の使用量を復元できない。検証には全履歴が必要。

日本版の実画面で未確認の項目は、フレンドポイント召喚と石召喚の区別、箱の切替条件、プレゼントの行と数量、各強化の対象・素材・保護表示・QP。[登録画面の照合・承認と結果確認](panels.md) を実装した。中断時は再送せず結果の照合を行う。素材・スキル枠・ベース礼装の選択は登録した画面で動作する。召喚、受取、強化の開始画面を開くまでの移動は手動で行う。

### 保存PNGからの照合

`review-actions YAML --frames --journal FILE` は YAML のあるディレクトリを基準に画像を読む。テスト用の新規ファイルを指定する。ゲーム用の台帳と共有しない。未確定の消費は予約したまま止まり、同じ記録IDで結果を再照合できる。

- `profile.size` は登録時の幅と高さ。`panels` の各画面に識別用の `title`、実行ボタンの `button`、除外する表示の `reject`、認識する `fields` を登録する。各画像の `rect` は左上の位置、幅、高さの順。
- 数値は `!digits`、登録画像からの候補選択は `!choices`、対象と素材は `!group` と `!rows` で定義する。所持枠や保護状態が読めないときに既定値を補わない。
- 各操作の `before`、`recheck`、`result` に確認前・送信直前・結果のファイル名を指定する。結果の証拠はモードごとに異なる。[保存画像と再起動のテスト](../../tests/action_frames.rs) に受け取りの例がある。

### Macでのモニターのオフライン検証

`cargo build --locked --bins` の後に `tests/monitor_offline.sh` を実行すると、開始条件、更新案内、画像登録、モード判定、操作承認、パネル編集、周回設定、サポートのサーバー設定を順番に検査する。YAMLの検証にはビルドしたRustの実行ファイルを使う。サポート画像の実データ照合、実際のウィンドウ表示、端末操作は含まない。更新案内・モード判定・操作承認の3本は開発時の模擬サービスにPythonを使用する。`tests/clean_checkout.sh` はRustとSwiftの必要なソースを新しいフォルダに抽出し、`tests/monitor_offline.sh --native-only` で残り5本を実行する。旧画像やPythonファイルは抽出しない。
