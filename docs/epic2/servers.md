# 画面の言語と手本の切り替え

## モニターで周回YAMLのサーバーを選ぶ

1. モニターの **設定** → **表示するゲームサーバー** で、周回YAMLのサーバー候補に出す地域を選ぶ。日本版（JP）、中国大陸版（CN）、繁体字版（TW）、英語版（EN）、韓国版（KR）から選べる。初回は日本版だけが表示される。
2. 新規作成では **設定** → **周回YAMLを新規作成** から地域を選ぶ。既存の設定では **周回YAMLを編集…** でファイルを開き、**サーバーを指定** を使う。地域はYAMLの `server` に `jp`、`cn`、`tw`、`en`、`kr` のいずれか として入る。
3. `quest`、`party`、戦闘手順を確認し、**設定を検証** を押す。**保存…** または **別名で保存…** で新しいファイルに保存する。周回に使うときは、モニターの **YAMLを選ぶ…** で保存先を選ぶ。

周回設定の一覧・詳細と取込の確認画面には、サーバーごとの検証済みの範囲、不足している手本、必要な検証を表示する。選べるサーバーでも、手本が足りなければ「手本不足」と示す。区分は [周回設定の取込・書出](config-transfer.md#サーバーの対応状況) を参照。

FGAの `showGameServer` と同じく、表示する地域の設定は周回設定と別に保存する。モニターで表示する地域を変更しても、選択済みの周回YAMLは引き続きそのYAMLに記載した地域を使う。

編集画面は、行頭の単純な `server: jp` のような指定を置き換える。値の引用符と行末コメントは残す。特殊なYAML構文で自動編集できない場合は `server` を直接修正し、**設定を検証** を押す。編集と保存時の検査はローカルの `fgo check --yaml-only` を使う。画像の取得、サーバーの自動判別、既存設定の移行は行わない。

## テンプレートと登録先

周回YAMLの直下に `server: jp`、`server: cn`、`server: tw`、`server: en`、`server: kr` のいずれかを指定する。
省略時は従来の日本版。値はログイン中のアカウントや実際のアプリを検出・変更しない。
画面の言語を確認して使う。中国版と台湾版の一連の周回や回復操作は未検証。

| server | 固定版Mashの手本 | 手元の登録先 |
|---|---|---|
| jp | servers/jp/templates | .local |
| cn | servers/cn/templates | .local/servers/cn |
| tw | servers/tw/templates | .local/servers/tw |
| en | なし | .local/servers/en |
| kr | なし | .local/servers/kr |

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

## 英語版・韓国版の手本を登録する

固定版Mashにはこの2言語の手本がない。自分で用意した画面から、固定版Mashの同じ役割の画像と同じ倍率と範囲で切り出す。日本版など他の言語の手本は代用しない。英語版なら `.local/servers/en/templates/` 直下に `server-en-`、韓国版なら `.local/servers/kr/templates/` 直下に `server-kr-` を付け、次の名前で配置する。

```text
button_support_form_confirm.png
dialog_refresh_support.png
button_mission_start.png
screen_battle.png
button_battle_speed_1.png
button_battle_speed_2.png
text_battle_result_equip_level_up.png
text_battle_result_loot_event.png
text_battle_result_loot.png
text_battle_result_bond.png
text_battle_result_exp.png
text_battle_result_bond_level_up.png
text_battle_result_master_level_up.png
text_battle_result_continue.png
text_battle_result_friend_request.png
dialog_ap_recovery.png
```

例として、英語版のサポート行の基準は `.local/servers/en/templates/server-en-button_support_form_confirm.png` になる。編成専用の手本ディレクトリを指定する場合はそちらにも同じ一式を置く。周回前の検査で不足を拒否する。周回中は台帳に紐づく手本のコピーを使う。画面上の位置や語句が異なる実際の英語版と韓国版は未検証。別言語の登録を参照しないことを代替画像で検査した。
