# FGO周回ツール（日本版・macOS）

Mac標準のiPhoneミラーリングに映ったサポート選択画面から、クエストごとの[YAML](examples/quest.yaml)を実行するRust CLIです。画面認識にはMashのPython処理、入力にはmirroir-mcpを使います。Kotlin、JVM、ADB、Tauriは不要です。

**実機での周回は未検証です。** [確認済みの範囲](docs/verification.md)は保存画像・模擬入力までです。[FGO利用規約第12条・第15条](https://www.fate-go.jp/info/userpolicy/index.html)を確認してください。自動操作の明示的な許可は確認できておらず、アカウントの制限・停止などの可能性があります。

## 準備

Apple Silicon MacでGit、Swiftを含むXcodeの開発ツール、rustup、uvを用意し、以降のコマンドはこのリポジトリのルートで実行します。初回はダウンロードが発生します。

```sh
export PATH="$HOME/.cargo/bin:$PATH"
rustup toolchain install 1.95.0
export RUSTUP_TOOLCHAIN=1.95.0
uv sync --frozen --python 3.12.9
uv run --frozen python scripts/prepare.py
cargo build --locked
mkdir -p .local/templates
cp examples/quest.yaml .local/quest.yaml
```

[固定版一覧](upstream.lock.json)の[Mash](https://github.com/ZaiZheTingDun/mash-app/tree/8a8ea31626ba65e88f23d1d7493f536c7bf524e8)と[mirroir-mcp](https://github.com/jfarcand/mirroir-mcp/tree/065777deb497f4f2b2da018e0cb7ebfc30a34d47)を `.local/upstream/` に取得します。先にprepareを実行してください。Rustのビルド時にMashの条件判定と座標を参照します。画像・モデルの利用条件は上流のLICENSEと[個別の通知](https://github.com/ZaiZheTingDun/mash-app/tree/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/THIRD_PARTY_NOTICES)を確認してください。ローカルの手本・履歴・権限ファイルはGit対象外です。

## 最初の1クエスト

例は **無制限・赤銅10個・黄金2個** です。そのまま実行せず、コピー側でまず `runs: 1`、`apples: []` に変更してください。クエスト、編成、サポートのクラスは手動で準備します。`quest` は表示名で、クエストの自動検索・本人の選択ミスの検出は行いません。

- `runs` は正の整数か `unlimited`。回復は `apples` の上から順に `bronze`（赤銅）、`blue`（青銅）、`silver`（白銀）、`gold`（黄金）などを個別に指定します。省略・上限0は使用禁止です。先の種類の在庫が不明なら停止します。
- `support` の条件はすべて満たす必要があります。`min_skills: [10, null, 8]` は第2スキル不問。`friends_only: true` はフレンド表示を要求します。`mlb` は礼装指定時に使い、最大解放ならtrue、未解放ならfalse、問わないときは省略します。`max_refreshes` は出撃ごとの更新上限で既定3、0で更新禁止です。
- `turns` に同じWaveを複数行書くとそのWave内で順に使います。前衛・スキル・対象・宝具の番号は左から1〜3。スキルを先に書き、宝具を含め3枚になるまで通常カードを色優先、同色は左から選びます。早期突破なら次のWaveへ進みます。各Wave最終行の `if_enemies_remain` は通常カードの追撃回数と優先順です。省略・上限到達なら停止します。

### 画像を登録する

`.local/catalog.json` を作成します。礼装の数値は手本ファイルと対応させるローカルの識別番号です。

```json
{
  "parties": {"周回編成A": "party.png"},
  "servants": {"アルトリア・キャスター": ["きみをいだく希望の星"]},
  "ces": {"カルデア・ティータイム": 42}
}
```

手元の横向きの保存画像をプレビュー等で切り抜き、拡大縮小せずPNGにします。ゲーム領域は16対9を想定し、左右対称の黒帯だけ自動除去します。ウインドウの大きさは手本取得時と揃えます。編成名とメンバーを識別できる切り抜きは `.local/party.png` に、それ以外は `.local/templates/` に置きます。

|ファイル|切り抜くもの|
|---|---|
|friend.png、任意のguest.png・follow.png|フレンド・ゲスト・フォローの各表示。名前や隣の行は含めない|
|ce-42.png|指定礼装の横長のアイコン。凸マークはMashが別判定|
|ready-N.png、spent-N.png|使うスキルの使用可能時と使用後。Nは前衛左から通しで1〜9。2人目の第1スキルなら4|
|target.png、np-N.png|対象選択の固有表示、使用可能な宝具ボタン（Nは前衛番号）|
|selected-1.png、selected-2.png|1枚目と2枚目を選択したことが分かる表示|
|loading.png、animation.png（任意）|ロードや演出の固有表示。未知画面のままなら停止|
|item-gold.png、confirm-gold-one.png、confirm-ok.png|黄金の選択アイコン、確認画面の種類と1個の表示を一緒に含む範囲、確定ボタン。種類ごとにgoldを置換|
|caster-off.png、caster-on.png|実機テストだけで使う術タブの未選択・選択状態|

回復を有効にする場合だけ `.local/templates/counts.json` も必要です。例は `{"ap":[0.1,0.1,0.05,0.04],"gold":[0.7,0.4,0.08,0.04]}`。数値はダミーです。黒帯を除くゲーム画面の左上を原点に、現在APと各種類の所持数の数字だけを囲む `[左, 上, 幅, 高さ]` を各軸の長さで割り、0〜1で指定します。

## 確認と実行

```sh
cargo run --locked -- check .local/quest.yaml
cargo run --locked -- inspect .local/quest.yaml --image /path/to/support.png
```

`check` は不足ファイルや形式を調べます。手本が正しい対象を表すかは画像で照合してください。`inspect` は入力を送りません。登録済みの編成画像があれば一部の手本がなくても使えます。候補の `None` は未確認です。

実機の読取にはMacでiPhoneミラーリングを接続・認証し、横向きで同じクエストのサポート選択を表示します。macOSの画面収録権限、操作する場合はアクセシビリティ権限も確認します。標準の接続先のみ対応します。

```sh
cargo run --locked -- inspect .local/quest.yaml
```

入力を許可する場合のみ[上流の権限設定](https://github.com/jfarcand/mirroir-mcp/blob/065777deb497f4f2b2da018e0cb7ebfc30a34d47/docs/permissions.md)に従い、プロジェクトの `.mirroir-mcp/permissions.json` に `{"allow":["tap","swipe"]}` を設定します。まず[実機の確認手順](docs/verification.md)で位置と表示を照合してください。**以下は実際に入力を送ります。**

```sh
cargo run --locked -- run .local/quest.yaml
# Ctrl+C で新規入力を止める。送信済みの操作は取り消せません。
cargo run --locked -- resume 実行ID
# 再開せず履歴を確定して終了する場合
cargo run --locked -- resume 実行ID --close
```

実行IDと消費枠は `.local/` のSQLiteに保存します。再開前に同じ設定と画像を維持し、同じクエストのサポート選択に手で戻します。未確定なら現在の在庫数や「完了」「中断」を求めます。不明なら空欄で中止してください。途中の戦闘復元、自動再接続、聖晶石・令呪の使用、コンティニュー、フレンド申請、売却は行いません。待機上限は120秒です。操作中はウインドウを移動したり、別の操作を重ねたりしないでください。

実行中の画像認識には起動時に照合した手本の一時コピーを使います。再開の回答後と入力前にも元ファイルを照合します。強制終了時は `.local/session-*` に手本のコピーが残る場合があります。画面キャプチャは保存しません。

**回復確定の直前に1個分を使用枠から差し引きます。** 異常終了後に在庫が元と同じでも、途中で同種のりんごを受け取った可能性があるため枠を戻しません。実際の消費より早めに上限に達する場合があります。送信済みか不明な確定操作は再送しません。
