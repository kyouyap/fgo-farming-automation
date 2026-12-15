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
- 枠番号やレベルは選択位置から補完しません。読み取れないレベル、別のサーヴァント、順番違いは停止します。未解放の枠も、見送りを設定して表示を照合できた場合を除き停止します。

## 一覧から強化する枠を開く

一覧を自動で操作する場合は、次のように `skill_menu` を追加します。例は320×180の合成テスト用で、目標を2枠だけ設定した場合です。実画面に合わせて、登録した全枠に1行ずつ用意してください。

```yaml
- screen: skill_menu
  title: {image: menu.png, rect: [0, 0, 40, 32]}
  button: {image: menu.png, rect: [200, 120, 60, 25]}
  fields:
    servant: !choices [{image: menu.png, rect: [10, 40, 20, 20], value: example}]
  skill_rows:
    - slot: 1
      area: [10, 65, 88, 50]
      button: {image: menu.png, rect: [10, 70, 35, 32]}
      level: !choices [{image: menu.png, rect: [50, 70, 25, 25], value: 9}]
    - slot: 2
      area: [100, 65, 88, 50]
      button: {image: menu.png, rect: [100, 70, 35, 32]}
      level: !choices [{image: menu.png, rect: [140, 70, 25, 25], value: 5}]
```

画面直下の `button` は一覧の基準位置です。操作するのは各枠の `button` だけです。枠同士、レベルとボタン、サーヴァント識別用の画像は重ねません。レベルは複数の `!choices` 候補または `!digits` で読み取ります。全枠が目標以上、レベルが不明、台帳のレベルと不一致なら入力しません。

枠を開く前に、選んだ枠と現在レベルに対応する `enhance` の手本を確認します。`enhance_ready` を使う場合も、この強化確認の手本が必要です。

## 実行と再開

一覧を開いてプレビューすると、目標に達した枠を飛ばし、最初の未達枠を選びます。枠を開くだけで1操作と数えます。単発の承認では強化せず、連続操作では対象と予算を再確認した上で同じ枠の強化を続けます。目標到達時や一覧に戻った時点で止まるので、次の枠は改めて一覧で承認します。

一覧を登録しない場合は指定順に強化画面を開いてプレビューします。すでに目標に達し記録がない枠は、ジョブを作成する前に対象から除外します。

進捗は `usage.skill_levels` に枠ごとに記録します。一覧から枠を選ぶときは、選んだ枠と、その時点ですでに目標に達している全枠のレベルを記録します。未記録の枠はレベルを表示しません。実行中に結果が不明になった場合は、GUIの結果照合または `panel-action <YAML> --check-result` を使います。予約した枠・レベル・QP残高が一致したときだけ確定し、確定済みの強化を再送しません。別の枠を表示した状態では照合できません。

## 素材不足の枠を見送る

`policy.skip_material_shortages: true` を設定すると、必要数より在庫が少ないことを画面で確認した枠を見送れます。既定は無効です。対象の全枠を含む `skill_menu` と、見送る枠用の `skip_skill_shortage` を登録します。次は合成画像の例です。実際の画面から素材不足の表示、閉じるボタン、各項目を個別に登録してください。

```yaml
- screen: skip_skill_shortage
  title: {image: shortage.png, rect: [0, 0, 40, 32]}
  button: {image: shortage.png, rect: [200, 120, 60, 25]}
  fields:
    servant: !choices [{image: shortage.png, rect: [10, 40, 20, 20], value: example}]
    slot: !choices [{image: shortage.png, rect: [38, 40, 20, 20], value: 2}]
    current: !digits [66, 40, 20, 20]
    shortage: !group
      material: !choices [{image: shortage.png, rect: [94, 40, 20, 20], value: stone}]
      required: !digits [122, 40, 20, 20]
      stock: !digits [150, 40, 20, 20]
```

見送れるのは、設定されたサーヴァントと処理順で選ばれた枠だけです。記録済みの現在レベルがあれば一致が必要です。QP不足、予算超過、数量の読み取り失敗から素材不足を推定することはありません。

素材不足の画面に到着した時点で連続処理は止まります。別の承認でその画面を閉じ、同じサーヴァントの一覧と記録済みのレベルを照合します。素材やQPを消費せず、次の枠を開くには一覧で改めて承認します。見送った枠と不足の内訳は `usage.skill_shortages` に保存され、同じジョブを再開したときも飛ばします。応答が途切れた場合は結果照合で一覧を読み取り、閉じる操作は再送しません。

固定版FGAの3枠それぞれの目標と処理順を参照しました。検証には合成画像と模擬MCPを使用しました。実機の日本版での証拠領域は未確認です。 [AutoSkillUpgrade.kt](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoSkillUpgrade.kt)

## 未解放のスキル枠を見送る

`policy.skip_locked_skills: true` を設定し、対象サーヴァントを確認できる `skill_menu` を登録します。未解放の表示は同じ枠の `level: !choices` に `value: locked` として登録します。次の例ではLv.1と未解放を別の画像で確認します。

```yaml
level: !choices
  - {image: skill-level-one.png, rect: [50, 70, 25, 25], value: 1}
  - {image: skill-locked.png, rect: [50, 70, 25, 25], value: locked}
```

数字を読めなかった場合は停止します。未解放表示が一意に一致した枠を飛ばし、次の対象枠を開く操作のプレビューに表示します。その操作を承認すると、見送った枠を `usage.locked_skills` に記録します。見送りにQPや素材は使いません。未解放の手本だけを登録した枠には、その枠の強化確認・結果の手本が不要です。

同じジョブで再開すると記録済みの枠を引き続き飛ばします。後から一覧を開いたときに未解放の記録と表示が異なる場合は停止します。開ける対象枠がなければ送信せず、その一覧から新しい台帳は作りません。固定版FGAは未解放と読取不能を区別します。日本版の未解放表示の登録は実機未検証です。 [AutoSkillUpgrade.kt](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoSkillUpgrade.kt#L124-L133)

最後の通常スキルをLv.10にした直後、ゲーム側でサーヴァントの選択が解除されることがあります。選択解除だけでは対象・最終レベル・消費QPを確認できないため、対象と結果を照合できる画面が見つかるまで予約を保持し、強化は再送しません。 [AutoSkillUpgrade.kt](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/entrypoints/AutoSkillUpgrade.kt#L233-L240)

## 一覧を見ながら目標を編集する

「周回外の操作」で `skill_upgrade` のYAMLを選び、「編集…」から「スキル一覧を読む…」を押す。ミラーに登録済みの本人とスキル一覧を表示しておく。画面収録が必要。別のサーヴァント、レベルの候補が重なる画像、読み取り中にウィンドウや認識結果が変わった場合は設定を変更しない。

- 現在レベルと設定済みの目標を枠ごとに表示する。Lv.6、9、10を一括指定した場合、すでにそれ以上の枠は現在レベルにする。未解放の枠は既存の設定を保つ。実際の見送り可否は実行時の設定に従う。
- 「下書きに反映」で登録済みの枠の目標だけを更新する。コメントや元の書式は引き継がない。「別名で保存…」の後に新しいファイルを明示的に選ぶ。ジョブ名、素材、QP上限、認識領域は維持する。使用済みのジョブの設定変更は既存の台帳が拒否する。未確定の操作があれば元の設定で結果を先に確認する。
- 内部では `panel-action 設定.yaml --read-skills` と `--set-skill-goals '{"1":6,"2":9,"3":10}'` が下書きを標準入力から読む。前者は同一の認識処理で2回照合する。後者は端末を使わず、差し替えたYAMLを再検証して返す。どちらも入力送信、台帳の作成、実行承認は行わない。

`tests/monitor_offline.sh` で模擬端末、Swiftの編集処理とRustの照合、別名保存を検査する。日本版の実機画面での編集は未検証。
