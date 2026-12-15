# 同じサーヴァントのスキル強化目標

1つの `panel-action` ジョブに、同じサーヴァントの最大3つの通常スキルを指定できます。従来の1枠の設定は `mode: enhance` と `target: {kind: skill, id: ..., slot: ...}` を使います。

```yaml
job: example-skills
policy:
  mode: skill_upgrade
  servant: example
  skill_goals: {1: 7, 2: 6, 3: 9}
  max_qp: 9000000
  materials: {gem: 12, stone: 8}
```

`skill_goals` のキーはスキル枠1〜3、値はLv.2〜10です。強化しない枠は省略します。指定した枠を番号順に処理します。QPと素材の上限はジョブ全体の累計です。

## 画面に登録する証拠

設定に `profile` を追加します。指定した各枠について、強化確認 `enhance` と結果 `enhance_result` を登録します。確認ダイアログを開く前の画面も使う場合は `enhance_ready` を登録します。どの画面も同じサーヴァントと枠を独立した領域で照合します。 [画面プロファイル](panels.md)

- 強化確認では `target.kind: skill` に相当する表示、サーヴァント識別子、枠番号、現在レベル、強化後レベル、レベル上限10、QP残高、消費QP、全消費素材とその総数を読み取ります。強化後は現在値から1段階だけ上がる必要があります。
- 結果では同じサーヴァントと枠、強化後レベル、消費差分と一致するQP残高を読み取ります。
- 枠番号やレベルは選択位置から補完しません。未解放、読み取れないレベル、別のサーヴァント、順番違いは停止します。

## 実行と再開

最初に指定した枠の強化画面を開いてプレビューします。連続操作を承認した場合も、その枠の目標に到達した時点で止まります。次の枠を画面で選択し、同じ設定で新しいプレビューを取ります。すでに目標に達していて記録がない枠は開始前に設定から除外します。

進捗は `usage.skill_levels` に枠ごとに記録します。未記録の枠はレベルを表示しません。実行中に結果が不明になった場合は、GUIの結果照合または `panel-action <YAML> --check-result` を使います。予約した枠・レベル・QP残高が一致したときだけ確定し、確定済みの強化を再送しません。別の枠を表示した状態では照合できません。

固定版FGAの3枠それぞれの目標と処理順を参照しました。検証には合成画像と模擬MCPを使用しました。実機の日本版での証拠領域は未確認です。 [AutoSkillUpgrade.kt](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoSkillUpgrade.kt)
