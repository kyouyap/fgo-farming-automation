# FGA の優先サポート選択

`support.fga_preferred` を設定すると、条件を満たした表示行のうち一番上を選びます。候補名を並べた順番は選択順に影響しません。分岐を併用する場合は、選ばれた行の中で最初に一致した分岐を使います。設定を省略した YAML には従来の優先順を適用します。 [FGA の選択処理](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/supportSelection/PreferredSupportSelection.kt)

```yaml
support:
  mode: preferred
  friends_only: true
  fga_preferred:
    servants: [caster_a, caster_b]
    friend_names: [player_a, player_b]
  preferred_ces:
    - {ce: イベント礼装, mlb: true}
    - {ce: 経験値礼装}
```

`servants` は顔画像、`friend_names` はプレイヤー名画像の登録名です。「サポート画像を登録…」で保存します。同じ対象に複数の再臨やロック表示がある場合は、同じ登録名にそれぞれの画像を保存します。顔、名前、礼装と既存のレベル・スキルなどの条件を同じ行で確認します。候補の切り抜きが複数の登録名に一致した場合、選択条件を満たしたとは扱いません。 [画像登録手順](../../README.md#画像を登録する) [FGA の名前照合](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/supportSelection/FriendSelection.kt)

`friends_only: true` のときは、フレンド、ゲスト、フォローのいずれか1種類の表示を確認します。そのうえで `friend_names` があれば登録名を照合します。ゲストとフォローの画像には既存の `guest.png` と `follow.png` を使います。出撃確認を省いた無制限の冠位分岐では、フレンドの表示が必要です。`friends_only` を省略すると名前による絞り込みは行いません。 [FGA の表示照合](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/supportSelection/SupportFriendChecker.kt)

サーヴァントまたは共通の礼装候補を指定します。共通の `ce` と `preferred_ces` を省略する場合は、`fga_preferred.equipped_ces: [イベント礼装, 経験値礼装]` のように装備を確認できる礼装を登録します。どれかの画像が通常礼装枠に一致した行だけが対象です。未登録の礼装や空欄の表示を読み取れなかった行は選択しません。礼装名と画像の登録方法は従来の礼装候補と共通です。 [礼装候補](ce-options.md) [FGA の礼装照合](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/supportSelection/CESelection.kt)

一覧の更新上限と代替選択は既存の設定に従います。先頭行への代替選択でも、指定した名前と `equipped_ces` の照合が必要です。

## FGA から画像を持ち込む

FGA の標準の出力は、720p の比較画像上でサーヴァントが 125×44、フレンド名が 200×55 です。縦横比を保った PNG も取り込めます。サーヴァントは 125×44、フレンド名は FGA のスクリプト上の 400×110 を基準に、整数ピクセルへの丸めを含めて 0.5〜4 倍が入力範囲です。 [FGA の切り抜き位置](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/SupportImageMaker.kt) [FGA の画面解像度](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/FgoGameAreaManager.kt)

対応する行が写ったサポート選択画面の保存 PNG を用意します。ゲーム部分が 1280×720 以上の画像を使い、同じ再臨・ロック表示の対象を写してください。切り抜きと画面を共通の解像度にそろえて照合します。指定した行の一か所だけで画像を確認できると、その行の保存画面から顔画像（85×68）または名前画像（180×21）を切り出して登録します。

```sh
cargo run --bin support-crops -- support.png --import-fga servant.png \
  --kind servant --row 1 --group caster_a
cargo run --bin support-crops -- support.png --import-fga friend.png \
  --kind friend --row 1 --group player_a
```

`--row` は、確認ボタンで識別した完全に見える行を上から数えた番号です。既定の保存先は `.local/support-library/<登録名>/` です。周回 YAML にサーバーや `mirror_canvas` がある場合は `--quest <YAML>` を指定して同じ設定を使います。`--group` の登録名を上記の `servants` または `friend_names` で参照できます。

別の行や複数の候補に一致した場合、照合位置と登録範囲が十分に重ならない場合、すでに別の登録名と一致する場合は保存が失敗します。サーヴァントは従来の 125×44 のスクリプト領域と、FGA の標準出力に対応する 250×88 のスクリプト領域を照合します。両方に一致した場合も保存できません。圧縮や縮小で特徴を確認できない画像や、同梱画像のうち対象と縦横比が異なるものには、FGA の画像作成機能で撮り直すか、既存の画像登録を使います。同じ保存先のファイルは上書きされません。

## 初回の手動選択から編成確認に戻る

[FGAの手動選択](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/supportSelection/ManualSupportSelection.kt)と同様に、手動選択が必要になった時点で自動操作を停止します。

初回に `support.mode: manual` または `support.fallback: manual` で停止したときは、手動でサポートを選択し、登録した編成を表示してください。GUIの再開候補「初回の手動選択後・編成確認」、または `fgo resume 実行ID --manual-party` を使えます。通常の出撃確認を省略する設定でも、この再開では必ず出撃前に承認を求めます。承認を見送った場合や、出撃の予約前に停止した場合は、確認済みの編成画面から同じ実行IDで再開できます。

ミラーリングで戦術分岐がない固定編成に限ります。実行ID、設定と手本、停止理由、未出撃、未確定消費がないことを確認します。編成や表示が変わると停止し、編成切り替えも行いません。連続出撃や手動選択直後に戦闘へ進んだ場合には使えません。
