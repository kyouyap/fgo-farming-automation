# 画像照合の類似度

クエストYAMLの `similarity` で、対象ごとの採用条件を厳しくできます。値は1〜100の整数で指定します。省略時は従来の判定を使います。指定した値と `minimum` は、既定の条件を超える場合にだけ効きます。

```yaml
similarity:
  minimum: 90
  mlb: 92
  stage_counter: 99
  np_card_type: 97
  np_card_detection: 93
```

| 項目 | 対象 | Rustの既定値 |
| --- | --- | --- |
| `minimum` | 登録済みサポート画像、通常・報酬礼装の識別、下記の判定の共通下限 | サポート画像98、礼装識別85 |
| `mlb` | 通常・報酬礼装の最大解放マーク | 70 |
| `stage_counter` | ミラーリングのWave・ターン数字と演出中の数字。通常表示のWave・ターンのOCRも対象 | 数字テンプレート98.5、初回の補助判定は背景補正後97.5かつ補正前96.5、Wave 2・3の補助判定は背景補正後98.5かつ補正前97.2、演出用は85または93、OCRは90〜98 |
| `np_card_type` | ミラーリングの宝具カード色。形の一致と各色の画素を照合する | 95 |
| `np_card_detection` | 使用可能な宝具の表示。対象はミラーリングの枠指定・名前指定と通常表示の枠指定 | ミラーリング86、通常表示94 |

`np_card_type` を指定すると宝具色の照合が有効になります。`mirrored: true` と、対象枠の `np-N-arts.png`、`np-N-buster.png`、`np-N-quick.png` のうち判定に使う手本を登録してください。編成分岐で別の手本フォルダを使う場合は、分岐先でも登録します。異なる色が既定の条件で競合した場合は色を確定しません。

候補の競合は既定の条件で検出し、競合がない場合に採用下限を確認します。高い値を設定しても、低いほうの候補を取り除いて残りを採用することはありません。画面の識別、保護対象・不一致を検出する手本、入力直前の再照合には既存の判定を使います。使える宝具、最大解放、Waveを判定できない場合は、各機能の未確認時の処理に従います。


ミラーリングの **Wave 1・1ターン目** は、戦闘HUDとAttackが見えていて、通常の数字判定に欠測がある場合に補助判定を使います。両方の数字について、補正前と背景補正後の画像がそれぞれの基準を満たし、同じ位置の「1」を指す必要があります。別の数字・照合位置が競合した場合は採用しません。高い `stage_counter` や `minimum` は補助判定にも反映されます。この補助判定は本家のWave変化追跡を移植するものではありません。

**Wave 2・3** は、戦闘HUDとAttackに加えて別の通常照合でターンが確定し、Waveだけが読めなかった場合に限り、背景補正前後の同じ位置で一致した数字を採用します。候補の競合やWaveがターンを超える場合は採用しません。操作直前の再照合と中断後の再開条件は変えません。詳細は `tests/issue_wave2_frame.sh` で非公開の保存画像から確認できます。

`support-crops --quest` による登録済み画像のプレビューは、`minimum` を周回時と同様に扱います。FGA画像の新規登録時は、既存登録との競合を検出するために登録用の条件を使います。

設定付きの保存画像は `fgo inspect quest.yaml --image FILE` で確認できます。周回YAMLを受け取らない `recognize` では既定値を使います。

固定版FGAは、共通値を画像照合の既定値と一部のWave判定に用います。Rustの対象範囲は上表のとおりです。RustではNP色と使用可否をカード画面で照合します。合成した登録画像、競合画像、ミラーリング画像の保存PNGを使って確認しました。 [FGA の設定値](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/prefs/src/main/java/io/github/fate_grand_automata/prefs/core/PrefsCore.kt) [FGA の共通照合](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/libautomata/src/main/java/io/github/lib_automata/ImageMatcher.kt) [FGA の宝具判定](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/ServantTracker.kt)

## モニターの Fine-Tune 画面

FGA互換モニターの Fine-Tune 画面では、5項目のうち「上書き」をオンにした項目だけを `similarity` に出力します。オフの項目は出力せず、上表のRustの既定値を使います。オンにした直後の値はFGAの初期値（基本80、凸判定70、Wave表示85、宝具カード色70、宝具検出80）で、50〜99%で変更できます。各行の下には、`fgo fga-fine-tune` が生成したYAMLをエンジンの型で読み直した対象ごとの実効値を表示します。設定を外しても実効値が変わらない場合は「効果なし」と表示します。宝具カード色をオンにすると、値にかかわらず宝具色の照合が有効になり、手本が必要になります。新 Wave 認識方式 (`stageCounterNew`) は保存だけで、編集できません。`fgo` を実行できない場合は実効値を表示しません。
