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

## 停止と検証

ストーリーの確認画面が現れず別画面に移った場合は停止する。同じ中断画面が続く場合は操作を繰り返さず待つ。画面を照合した操作は送信前に台帳へ予約する。送信結果が不明でも予約は残る。再開後も、同じ出撃で予約済みの中断画面が現れたら停止する。次の出撃から、各中断画面を1回ずつ操作できる。中断画面は再起動後の再開位置に使えない。報酬画面で操作しても勝利を加算しない。周回目標や戦利品の停止条件に達した時点で終了する。

比較元のFGAはストーリースキップから確認までを固定位置で続けて押す。通信再試行は出撃やサポート更新などでも使う。Mashは画面と要素を分けて照合する。ここではMashと同様にスキップと確認を別の画像で確認し、勝利後に通信再試行を限定した。[FGAの周回処理](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoBattle.kt) [FGAの通信再試行](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/ConnectionRetry.kt) [Mashの日本版認識設定](https://github.com/ZaiZheTingDun/mash-app/blob/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/src-tauri/resources/servers/jp/cv.json)

`cargo test --locked --test flow --test replay --test mirror` で等倍・Retinaの合成PNG、模擬端末の送信順、一時台帳での停止と再開、撤退成功・不一致・途中停止を確認する。実画面の手本収集、実機による通信再試行・特殊報酬・撤退の再現、勝利確認より先に出る特殊報酬は未検証。礼装詳細の自動撮影と復活の操作は対象外。
