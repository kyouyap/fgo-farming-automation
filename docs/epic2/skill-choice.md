# 選択式スキル

ミラーリングで、発動後に2択・3択や前衛の対象選択が続くスキルには `skill_choice` を指定します。`servant` と `slot` は現在の前衛位置とスキル枠の番号です。基本の `skill` と同じく、ほかのスキルや宝具と一緒にターンの `actions` に置けます。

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

`choices` には表示順に `{dialog: 選択肢の登録名, option: 番号}` または `{dialog: 対象画面の登録名, target: 前衛枠}` を並べます。対象→対象、選択肢→対象、対象→選択肢を同じ形式で指定できます。発動後に表示される各段階に、互いに区別できる別の登録名を使います。

```yaml
skill_choice_dialogs:
  first-target:
    title: [228, 74, 160, 26]
    targets:
      1: [138, 218, 80, 28]
      3: [450, 218, 80, 28]
```

このダイアログで前衛3枠を選ぶ段階は `{dialog: first-target, target: 3}` です。`targets` には、その画面に表示されるすべての対象を、実際に対応する前衛枠1〜3で登録します。表示人数や位置が異なる編成では、その配置に合わせて手本を登録します。`option` は `options` の1始まりの番号で、`option_count` を指定すると選択肢の数も検査します。

ダイアログを照合したら指定したボタンを1回押します。最後に同じターンの戦闘画面が戻り、指定したスキルが使用済みと確認できたら次の行動に進みます。

## 手本を登録する

1. ミラーリング画面を868×440に揃え、`preview.json` の `battle.cards` を左端、y=39を上端とする697×392の範囲を切り出します。`title`、`options`、`targets` の座標はこの範囲内の `[左, 上, 幅, 高さ]` です。
2. ダイアログを特定できるタイトルと、文字やアイコンで区別できるすべての対象枠または選択肢を設定します。範囲の中央は、実際に押せる場所に置きます。各領域は重ねず、1辺8ピクセル以上にします。上の座標は例です。
3. 編成の手本フォルダに、指定範囲と同じ寸法の `skill-choice-example-title.png`、`skill-choice-example-option-1.png`、`skill-choice-example-option-2.png` を置きます。3択の場合は3番目も登録します。対象選択の例では `skill-choice-first-target-title.png`、`skill-choice-first-target-target-1.png`、`skill-choice-first-target-target-3.png` を置きます。`fgo check` で手本の読み込みと区別を確認できます。

タイトルとすべての対象枠または選択肢が一致し、ダイアログを一意に特定できる場合だけ押します。操作対象の一部が隠れている場合や、予定外の画面が見えた場合は停止します。同じダイアログが残っていても選択を繰り返しません。選択後に宝具色が変わるスキルも、後続のカード画面で使用可能な宝具と色を照合します。 [固定版 FGA の選択処理](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/Caster.kt)

## 単一の味方を選ぶスキル

ミラーリングで通常の `skill.target`、条件付きの `skill.target`、`master_skill.target` を使うには、共通の対象選択ダイアログを `single-target` という名前で登録する。例は前衛2を選ぶ場合。

```yaml
skill_choice_dialogs:
  single-target:
    title: [200, 110, 32, 12]
    targets: {2: [220, 205, 32, 12]}
turns:
  - wave: 1
    actions:
      - skill: {servant: 1, slot: 2, target: 2}
      - master_skill: {slot: 2, target: 2}
```

`skill-choice-single-target-title.png` と `skill-choice-single-target-target-2.png` を用意する。対象を複数登録する場合、毎回すべての対象枠が見える必要がある。異なる画面を出す前衛スキルには個別の `skill_choice` を使う。位置やターンが途中で変わったら停止し、同じ対象選択画面が残っても再送しない。選択後にスキルの使用済み表示を確認する。通常の16:9表示では従来の `target.png` を使う。

## 前衛2人の対象選択

2人の味方が表示された画面で `left` と `right` を使うには、`skill_choice_dialogs` に2人用の手本を登録します。見出しと左右それぞれのボタンを、697×392に揃えた画面から切り出します。

```yaml
skill_choice_dialogs:
  single-target-two:
    title: [200, 110, 32, 12]
    two_targets: [[240, 205, 32, 12], [430, 205, 32, 12]]
```

座標は例です。`two_targets` の順は左、右です。同じ登録名で `skill-choice-single-target-two-title.png`、`skill-choice-single-target-two-target-1.png`、`skill-choice-single-target-two-target-2.png` を置きます。両側の対象と見出しの一致を確認してから押します。

数字の前衛枠を指定する場合は、通常の `single-target` も登録します。発動前の戦闘画面で2人の枠を確認できた場合に、残った順で左と右に対応付けます。例えば前衛1と2が確認できた場合、前衛2は右になります。前衛1と3が確認できた場合、前衛2への指定は停止します。枠の確認が不足する場合は停止します。合成画像と模擬観測で左右と対応付けを検証しました。実機の2人用画面での照合は未確認です。 [FGA の対象割り当て](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/Caster.kt)

### 前衛が1人のとき

数字による味方対象に対して、通常の `single-target` に加えて次のように登録できる。座標は合成試験の例である。

```yaml
skill_choice_dialogs:
  single-target: {title: [200,110,32,12], targets: {1: [220,205,32,12]}}
  single-target-one: {title: [200,110,32,12], targets: {2: [330,205,32,12]}}
```

発動前に確認できた前衛が指定した1枠だけで、単騎専用の見出しと中央ボタンの両方が一致した場合に、中央（2）を選ぶ。手本は `skill-choice-single-target-one-title.png` と `skill-choice-single-target-one-target-2.png`。3人時の中央と区別できる印を使う。別の前衛への振り替えは行わない。単騎の登録名を選択式スキルで直接指定することもできない。実際の日本版の画面は未検証。
