# 周回中のストーリー・通信・報酬・敗北画面

クエスト YAML の `flow` に、識別する画面とボタンを登録する。既存の YAML は設定を追加せずに使える。操作ボタンを省いた画面では手動確認のために停止する。

| 設定キー | ボタンを登録した場合の操作 |
| --- | --- |
| `story_skip` | 出撃直後の戦闘操作前、または勝利確定後にスキップを開く。 |
| `story_confirm` | 同じ出撃でスキップを開いた直後に確認ボタンを押す。2画面を別々に照合する。 |
| `network_retry` | 勝利確定後の精算操作の直後に、ゲーム内の再試行を1回押す。出撃・戦闘・回復が未確定の間は停止する。MacとiPhoneの接続断は既存のミラーリング処理が扱う。 |
| `bond_reward`、`quest_reward`、`ce_details` | 勝利確定後に各報酬画面の登録ボタンを押す。 |
| `defeat` | 停止理由に敗北を記録する。勝敗の照合が済むまで出撃は未確定として台帳に残る。 |

## 画像を登録する

編成の手本ディレクトリに、画面の識別用に `flow-<設定キー>-anchor.png`、操作する場合はボタンの `flow-<設定キー>-button.png` を置く。手本ディレクトリは通常 `.local/templates`。戦術に分岐がある場合も、主編成の手本を使う。

画像はゲームの表示領域を697×392に補正してから切り出す。ミラーリングでは `preview.json` の `battle.cards` が左端、上端は39。座標は補正後のゲーム領域を基準に左、上、幅、高さの順に指定する。画面を特定できる固有の見出しと、ボタン中央に収まる絵柄や文字を別々に切り出す。各辺は8ピクセル以上。敗北時の停止だけを使う場合は `defeat` のボタンを省く。ストーリーを操作する場合は両画面の手本を登録する。

以下の座標は記述形式の例。実際の保存PNGから位置とサイズを測る。

```yaml
flow:
  network_retry:
    anchor: [100, 110, 16, 12]
    button: [501, 298, 16, 12]
  defeat:
    anchor: [340, 110, 16, 12]
```

`fgo check QUEST.yaml` は、画像の有無、寸法、識別に使える濃淡を確認する。保存PNGの画面種別は `fgo inspect QUEST.yaml --image FRAME.png` で確認できる。2種類の画面、既存の操作画面との重なり、片方の画像だけが見える場合は `flow_uncertain` として停止する。送信直前にも同じ画像、位置、ウインドウを照合する。

## 敗北後に撤退する

既定では敗北画面で停止する。撤退を有効にする場合は `withdraw_on_defeat: true` を設定し、以下の4画面を `flow` に登録する。各画面の固有の見出しや目印を切り出し、遷移前後の画面で同時に一致する画像は避ける。

| 設定キー | 画面 | 登録ボタン |
| --- | --- | --- |
| `defeat` | 戦闘中の敗北ダイアログ。 | 撤退を選択 |
| `withdraw_confirm` | 撤退の確認ダイアログ。 | 撤退を確定 |
| `withdraw_result` | 撤退後の敗北結果。 | 結果を閉じる |
| `withdraw_end` | 結果を閉じた後の遷移先。 | 省略 |

[FGA の撤退処理](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/Withdraw.kt) と同じ順にボタンを操作する。復活・令呪・聖晶石を使う操作は対象外。各ボタンは出撃ごとに送信前に1回だけ予約する。最後の画面を連続した2回の取得で確認したら、その出撃を撤退として台帳へ記録して停止する。勝利数は増えず、次の出撃には進まない。

画面が一致しない場合や、途中で停止した場合は出撃結果が未確定のまま残る。再起動しても撤退操作はやり直せない。実画面で結果を確認し、必要なら `fgo resolve RUN_ID --departure N --outcome abort` で台帳を照合する。

## 初回クリア報酬で停止する

`stop_on_first_clear_rewards: true` を設定し、初回クリア報酬専用の2箇所を登録する。例えば日本版では `QUEST CLEAR` の文字を `flow-first_clear_reward-anchor.png`、同じ報酬画面の `報酬入手` を `flow-first_clear_reward-proof.png` にする。それぞれが占める範囲を指定する。

```yaml
stop_on_first_clear_rewards: true
flow:
  first_clear_reward:
    anchor: [60, 40, 360, 66]
    proof: [440, 37, 200, 67]
```

座標は697×392に補正した保存画像から測る。既存の `quest_reward` には、初回クリア報酬と区別できる別の報酬画面を登録する。両方に一致する画像や、一方の手本しか一致しない画像では操作を保留する。

2枚続けて初回クリア報酬を照合できた場合に、現在の出撃の勝利と設定済みの戦利品が記録済みなら、報酬を閉じずに終了する。勝利の記録はそのまま使う。勝敗または戦利品が未確定の場合は手動照合のために停止する。既存の周回数や戦利品の目標が先に成立した場合は、その画面で終了する。

## 絆画面をPNGで保存する

`screenshot_bond: true` を設定すると、絆の結果と絆レベルアップ画面を2枚照合し、進める前に保存する。ボタンつきで照合した `flow.bond_reward` の報酬画面も対象。画面が切り替わる途中は再取得する。

保存先は `.local/bond/<実行ID>/`。ファイル名は出撃番号、画面種別、PNGのSHA-256を含む。内容が同じ画像は1枚を保持する。ファイルと保存用ディレクトリは所有者専用で作成し、シンボリックリンクや既存ファイルの上書きは拒否する。保存画像は端末の外に送られない。

FGAは初回クリア報酬の画面で周回を終了し、絆レベルアップと絆礼装報酬の画像を保存する。 [周回処理の比較元](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoBattle.kt) [画像保存の比較元](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/ScreenshotDrops.kt)

## 停止と検証

ストーリーの確認画面が現れず別画面に移った場合は停止する。同じ中断画面が続く場合は操作を繰り返さず待つ。画面を照合した操作は送信前に台帳へ予約する。送信結果が不明でも予約は残る。再開後も、同じ出撃で予約済みの中断画面が現れたら停止する。次の出撃から、各中断画面を1回ずつ操作できる。確認済みの勝利と戦利品が揃った初回クリア報酬では `--results` で再開できる。報酬画面で操作しても勝利を加算しない。周回目標や戦利品の停止条件に達した時点で終了する。

比較元のFGAはストーリースキップから確認までを固定位置で続けて押す。通信再試行は出撃やサポート更新などでも使う。Mashは画面と要素を分けて照合する。ここではMashと同様にスキップと確認を別の画像で確認し、勝利後に通信再試行を限定した。[FGAの周回処理](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoBattle.kt) [FGAの通信再試行](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/ConnectionRetry.kt) [Mashの日本版認識設定](https://github.com/ZaiZheTingDun/mash-app/blob/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/src-tauri/resources/servers/jp/cv.json)

`cargo test --locked --test flow --test replay --test mirror` で等倍・Retinaの合成PNG、模擬端末の送信順、一時台帳での停止と再開、撤退成功・不一致・途中停止、初回クリアの終了条件、絆画面の保存判定を確認する。固定版Mashの日本版保存画像で初回クリア・通常の戦利品・絆レベルアップの区別を検証する。実機による通信再試行・特殊報酬・撤退・絆画像の保存は未検証。礼装詳細の自動撮影と復活の操作は対象外。

## 礼装詳細で周回を止める

`stop_on_ce_get: true` と `flow.ce_details` の識別画像・ボタン画像を登録する。勝利が確定し、戦利品の集計とAP回復の処理が残っていない状態で、礼装詳細が連続2画面で一致すると、閉じるボタンを押さずに終了する。勝利を追加計上しない。勝敗や集計が未確定なら停止して確認を求める。設定を省略した場合は従来の閉じる処理を維持する。戦利品一覧の星5礼装を数える `loot.five_star_ce` とは独立した設定。合成画像・模擬端末で確認済み。日本版の礼装詳細の保存画像と実機では未確認。

## クエスト一覧から新規に開始する

`flow.quest_menu` にクエスト名、難易度やAP、同じ行のタップ位置を登録し、一覧を開いて新規実行する。各領域は重ならないようにする。通常のサポート一覧からも開始できる。再開時・連続出撃時は一覧の選択を行わない。比較元のFGAが先頭行を選ぶ箇所で、登録した3領域が一致した場合だけその行を選ぶ。新しい一覧で位置がずれたら再登録する。

`quest_open` は、サポート選択に進むだけの確認画面がある場合に追加する。確認文とダイアログ固有の表示を照合する。一覧にも残る背景は確認の根拠にできない。ダイアログで対象を特定できないため、`quest_open` の操作前には常に[モニター](gui-confirm.md)またはCLIで確認を求める。直接出撃するボタンや消費の確定ボタンは登録しない。各段階で `anchor` と `button` に加えて `flow-<設定キー>-proof.png` を用意する。以下の数値は合成テストの例。

```yaml
flow:
  quest_menu: {anchor: [100,110,16,12], proof: [140,110,16,12], button: [501,275,16,12]}
  quest_open: {anchor: [180,110,16,12], proof: [220,110,16,12], button: [501,293,16,12]}
  inventory_full: {anchor: [300,110,16,12]}
  out_of_pods: {anchor: [260,110,16,12]}
  pod_confirm: {anchor: [340,110,16,12]}
```

所持枠不足、ポッド不足、ポッド消費確認は識別用の画像だけで停止する。初回選択直後のAP不足でも停止する。連続出撃の回復予算を初回選択には使わない。一覧を操作してから出撃予約までに止まると、サポート・回復を含む再開を禁止する。画面と消費状況を確認後、実行IDを指定し `resume ID --close` で閉じる。開始後のストーリーは登録したスキップと確認の両画面を順に照合する。`interlude_end` は勝利と戦利品を確定した後に限り、登録した閉じるボタンを操作する。周回目標や戦利品の停止条件を満たした場合は、その時点で終了し、幕間終了まで進めない。

`cargo test --locked --lib japanese_menu` は固定版Mashの日本版の幕間一覧・確認画像から手本を一時作成し、同じ画像で位置を確認する。この2枚はそれぞれの画面の見本で、同じ行を選択した連続記録ではない。行位置の異なる一覧2枚、マップ、中国版一覧では操作候補を出さない。別の撮影時点の正例や実機の連続操作は未検証。`cargo test --locked --test flow` は合成PNGから模擬端末で選択、確認、編成、勝利までを検証する。
