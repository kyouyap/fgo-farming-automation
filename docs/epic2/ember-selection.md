# サーヴァント強化の種火自動選択

実行するサーヴァントと、種火の種類ごとの累積上限をタスク YAML に指定します。必要な画面を登録したタスクで `ember_selection` を追加すると、有効になります。

```yaml
policy:
  mode: enhance
  target: {kind: servant, id: my_servant}
  goal: 65
  max_qp: 100000
  materials: {gold_ember: 20, silver_ember: 10}
  ember_selection:
    max_embers: 5
    allow_minimum: true
```

`max_embers` は1回の強化で選択できる個数で、1〜20を指定できます。`allow_minimum` の初期値は `false` です。最小数での強化を使う場合は `true` にします。概念礼装、スキル、`pick_materials` との併用は対象外です。素材名は実物を識別できる登録値と一致させます。

## 登録する画面

| 画面 | ボタン | 読み取る項目 |
| --- | --- | --- |
| `choose_embers`、`choice.mode: auto_fill` | 種火の選択を確定 | `choice` に `target`、`current`、`level_cap`、`qp`、`mode` |
| `choose_embers`、`choice.mode: check_low_qp` | QP不足の確認画面へ進む | 上記の `choice` と `required_qp`。表示された必要QPが残高より大きい場合のみ |
| `choose_embers`、`choice.mode: minimum` | QP不足の確認画面から最小数を選ぶ | 上記の `choice` と `required_qp`。表示された必要QPが残高より大きい場合のみ |
| `ember_ready` | 選択を終えた強化画面の確認ボタン | `target`、`current`、`level_cap`、`after`、`qp`、`cost`、`selected_total`、`selected`。同レベルの強化には `exp` も必要 |
| `enhance` | 最終確認の実行ボタン | `ember_ready` と同じ項目 |
| `enhance_result` | 結果画面のボタン | 既存の強化結果と同じ項目。大成功などで予定レベルが変わる場合や返還がある場合は対応する結果の証拠も登録 |

`choice` は `!group`、`selected` は `!rows` で指定します。素材行ごとに `item`、`quantity`、`stock`、`protected`、`equipped` を読み取ります。見出し、操作ボタン、読取項目を独立した範囲に登録してください。種火を選ぶだけのボタンと、QPを払う最終決定ボタンを別々に登録します。QPや対象を画面で照合できない場合は進みません。

FGA の `AutoServantLevel.kt` では、種火選択の確定後に強化画面を開き、QP不足時には最小選択のボタンを押します。こちらでも必要な場合は `check_low_qp` を明示的に承認し、照合したQP不足の画面から改めて `minimum` を承認します。先にQP不足の画面が出た場合は直接 `minimum` を確認できます。ゲーム内の自動投入設定に対応する画面では、ゲーム側で設定を切り替えてから自動選択ダイアログを表示してください。このタスクはゲーム内のトグルを操作しません。

## 実行と再照合

1. `panel-action task.yaml` で種火選択の対象と残高を確認し、同じ YAML に `--approve-once TOKEN` を付けて承認します。まとめて実行を指定しても、この操作で送る入力は一つです。QPと素材の消費はありません。
2. 選択後の個数、在庫、保護・装備状態、QP、強化後のレベルを照合します。最小選択の場合は合計1個のみ受け付けます。操作が途中で止まったときは、画面を保ったまま `--check-result` で照合します。このコマンドは入力を送りません。
3. 改めてプレビューし、選択した種火と消費予定を確認してから新しい承認値を使います。表示した素材の種類・個数・QP・レベルが選択結果の記録と違えば停止します。強化を実行した後も、次の種火を選ぶには新しいプレビューと承認が必要です。

登録画面で読み取れない値、選択前後の別対象、種火の上限や累計QPの超過を検出した場合は消費に進みません。実機では未確認です。
