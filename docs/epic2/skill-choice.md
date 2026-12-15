# 選択式スキル

ミラーリングで、発動後に2択または3択のダイアログが出る前衛スキルには `skill_choice` を指定します。`servant` と `slot` は現在の前衛位置とスキル枠の番号です。基本の `skill` と同じく、ほかのスキルや宝具と一緒にターンの `actions` に置けます。

```yaml
mirrored: true
skill_choice_dialogs:
  example:
    title: [228, 74, 160, 26]
    options: [[170, 211, 100, 28], [365, 211, 100, 28]]
turns:
  - wave: 1
    actions:
      - skill_choice:
          servant: 1
          slot: 3
          choices: [{dialog: example, option: 2}]
      - np: 1
```

複数のダイアログが連続するスキルでは、表示順に `choices` を並べます。同じスキル内の各ダイアログには、互いに区別できる別の登録名が必要です。`option` は対応する `options` の1始まりの番号です。スキル発動後に画面を照合し、選択肢の中央を1回押します。最後に同じターンの戦闘画面が戻り、指定したスキルが使用済みと確認できたら次の手順に進みます。

## 手本を登録する

1. ミラーリング画面を868×440に揃え、`preview.json` の `battle.cards` を左端、y=39を上端とする697×392の範囲を切り出します。`title` と `options` の座標はこの範囲内の `[左, 上, 幅, 高さ]` です。
2. ダイアログを特定できるタイトルと、文字やアイコンで区別できる各選択肢を設定します。選択肢の範囲の中央は、実際に押せる場所に置きます。各領域は重ねず、1辺8ピクセル以上にします。上の座標は例です。
3. 編成の手本フォルダに、指定範囲と同じ寸法の `skill-choice-example-title.png`、`skill-choice-example-option-1.png`、`skill-choice-example-option-2.png` を置きます。3択の場合は3番目も登録します。 `fgo check` で手本の読み込みと区別を確認できます。

タイトルとすべての選択肢が一致し、ダイアログを一意に特定できる場合だけ押します。選択肢の一部が隠れている場合や、予定外の画面が見えた場合は停止します。同じダイアログが残っていても選択を繰り返しません。選択後に宝具色が変わるスキルも、後続のカード画面で使用可能な宝具と色を照合します。 [固定版 FGA の選択処理](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/Caster.kt)
