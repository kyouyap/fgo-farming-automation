# FGA の戦闘コマンドを取り込む

周回モニターの「設定」から「FGAコマンドをYAMLに変換…」を開き、FGA 設定の `skillCommand` の値を貼り付けます。「YAMLをプレビュー」で変換結果を確認し、「turns をコピー」でコピーします。変換ウィンドウは設定ファイルを書き換えません。

CLI では `fgo import-turns` が同じ `turns` を標準出力に表示します。

```sh
fgo import-turns 't2a3n14,0,#,x236'
```

出力の `turns` 全体を対象のクエスト設定に貼り付け、編成と魔術礼装に合っているか確認します。交代後のスキル・宝具は交代後の前衛位置です。貼り付けた設定は `fgo check --yaml-only quest.yaml` で検査できます。`import-turns` は端末、設定ファイル、台帳にアクセスしません。

| FGA コード | YAML |
| --- | --- |
| `a`〜`i` | 前衛1〜3のスキル1〜3を左から指定。直後の `1`〜`3` は単一の味方対象 |
| `j`〜`l` | 魔術礼装のスキル1〜3。直後の `1`〜`3` は単一の味方対象 |
| `t1`〜`t3` | 上段左から1〜3の敵を選択 |
| `x` に `1`〜`3` が2桁 | スキル3のオーダーチェンジ。前衛1〜3、控えの1〜3は YAML の4〜6 |
| `4`〜`6` | 前衛1〜3の宝具。並べた順に指定 |
| `n0`〜`n2` | 宝具の前の通常カード枚数。先行カードがある場合は宝具が必要で、合計は3枚まで |
| 空のターン、`0` | スキル・宝具の追加指定なし。通常カードはクエスト側の優先順を使う |
| `,`、`,#,` | 同じ Wave の次ターン、次の Wave |

令呪、複数対象、選択肢付きスキル、変身コードはエラーになります。攻撃指定の後ろにスキル・敵指定・交代が続く入力、同じターンでの宝具枠や `n` の重複、空白や未知の文字も拒否します。エラーには先頭を1とするバイト位置を表示し、途中までの YAML は出力しません。カード優先順、追撃、自動発動などはクエスト側に設定します。 [固定版FGAのルール](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/models/AutoSkillCommand.kt) [固定版FGAのターン区切り](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/models/WaveTurn.kt)
