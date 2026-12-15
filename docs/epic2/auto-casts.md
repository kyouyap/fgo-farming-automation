# 条件付きスキルと宝具の反復

ミラーリング用 YAML の各ターンに `auto_casts` を指定できる。`if_enemies_remain.auto_casts` は同じ Wave の追撃に適用する。追撃回数は `if_enemies_remain.max_turns` で指定する。各候補は1ターンにつき1回まで発動する。

```yaml
mirrored: true
turns:
  - wave: 1
    actions:
      - {enemy_target: 2}
      - {np: 3}
    auto_casts:
      skills:
        - skill: {servant: 2, slot: 1, target: 3}
          when: {priority_enemy: true, actor: reserve}
      nps:
        - {np: 1, if_enemy_target: 2, when: {priority_enemy: true}}
    if_enemies_remain:
      max_turns: 2
      auto_casts:
        nps:
          - {np: 3}
```

- `servant` と `np` は現在の前衛枠で、左から1〜3。同じスキル枠や宝具枠をリスト内で重複指定できない。
- `when.priority_enemy: true` は、選択中の敵の欄に `DANGER` または `SERVANT` の表示がある場合に発動を許可する。他の敵の表示では発動しない。`if_enemy_target` と併記した場合は両方を満たす必要がある。
- `when.actor` は発動元に登録した前衛の識別子を指定する。交代後も、指定した前衛枠の名前が一致した場合だけ発動する。識別できない候補は飛ばす。自動宝具はカード画面でも照合し、選択予定に組み込んだ後に名前が変化した場合は停止する。
- `if_enemy_target` は敵枠1〜3。指定した敵が表示され、戦闘画面でその敵が選択されていると確認できたときに候補になる。省略した場合は敵の選択状態を条件にしない。
- 明示した敵指定、スキル、交代の後に、自動スキルを YAML 順で確認する。使用可能と認識したスキルだけを押し、使用済みを確認してから次へ進む。明示済みのスキル枠は除外する。
- カード画面で明示した宝具をすべて確認してから、自動の候補を使用可能なものから YAML 順で追加する。明示済みの宝具枠は除外する。`cards_before_np` と明示宝具を含めて3枚の範囲に収める。選択を始めた後は宝具の追加や入れ替えを行わない。
- 自動発動を指定した1ターン目で中断した場合は、戦闘を手動で解決する。
- スキル・宝具と敵枠の手本は `fgo check` と実行前の手本検査で確認する。

## 手本を登録する

`when.priority_enemy` には `preview-danger.png`、`preview-servant.png` と3つの敵枠、敵の選択表示の手本が必要。敵の切り替えも行う場合は `actions` に `auto_target` を指定する。 [優先敵の指定](auto-target.md)

`when.actor: reserve` には、編成の手本フォルダに `cast-actor-reserve.png` を置く。識別子には半角小文字、数字、ハイフンを使う。868×440に揃えたミラーリングの戦闘画面で、発動元の名前を82×12で切り出す。左上は y=407、x は `preview.json` の `battle.skills` に前衛枠に応じて77、250、421を加えた位置。分岐に別の手本フォルダがある場合は同じ名前の手本を分岐先にも置く。同じ名前が複数枠に見える場合は発動元を確認できない。


## サーヴァントを指定して複数Waveで繰り返す

名前で追跡する候補は、ミラーリング用 YAML のトップレベルの `spam` に指定する。

```yaml
spam:
  reserve:
    skills:
      - {slot: 1, waves: [1, 2], mode: danger, target: self}
    np: {waves: [2], mode: always}
```

前衛で名前を一意に読み取れた場合、その時点の枠から登録済みのスキルや宝具を使う。オーダーチェンジ後と次ターンでは名前を読み直す。Waveを省略すると設定済みのすべてのWaveで、追撃を含めて候補になる。`mode` の既定値は `always`。`danger` は、現在選択している敵に `DANGER` または `SERVANT` が確認できたときに有効になる。

スキルは明示手順、各ターンの `auto_casts`、`spam` の順に判定する。`spam` の中は前衛の左から、同じサーヴァントはスキル番号順に確認する。使用済みと照合できるまで次の操作に進まない。宝具は明示宝具と各ターンの自動宝具を優先し、残り枠に `spam` の候補を加える。

`target` には前衛枠1〜3、発動元を選ぶ `self`、2人用の `left` と `right` を指定できる。`self` には `skill_choice_dialogs.single-target` の前衛3枠を登録する。左右を使う場合は `single-target-two` を登録する。2人用の画面が表示されたとき、数字と `self` は発動前に確認した2人の並びから選ぶ。 [2人用の対象画面を登録する](skill-choice.md#前衛2人の対象選択)

各手本フォルダに、照合する名前の `cast-actor-reserve.png`、スキルごとの `spam-reserve-ready-1.png` と `spam-reserve-spent-1.png`、宝具の `spam-reserve-np.png` を置く。スキルアイコンは既存の `ready-*.png` と同じ1920×1080のゲーム領域から、宝具は既存の `np-*.png` と同じ位置・倍率で切り出す。どちらも現在の前衛枠で同じ手本を使う。

FGAの実装は編成上の枠と現時点の前衛枠を追跡し、Waveと優先敵の選択結果に応じてスキル・宝具を繰り返す。 [FGA のスキル反復](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/SkillSpam.kt) [FGA の宝具反復](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/Card.kt) [FGA の危険判定](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/Caster.kt)

`cargo test --locked --test auto_casts --test battle --test catalog --test fallback` で、発動条件、使用済みの確認、追撃上限、必須宝具の不足を検査する。研鑽戦Ⅵの保存PNGでは、条件付きスキル1回と使用済みの認識を確認した。別のカード画面列で攻撃、明示宝具、自動宝具、通常カードの順に予定操作を確認した。実機でのタップと連続周回は未検証。

保存した日本版の戦闘画面とカード画面で発動元の名前を読み、同名を2枠に置いた合成画面では照合を拒否した。交代後のスキルと、未選択の自動宝具の発動元が変化した場合は模擬観測で確認した。
