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
        - {skill: {servant: 2, slot: 1, target: 3}, if_enemy_target: 2}
      nps:
        - {np: 1, if_enemy_target: 2}
    if_enemies_remain:
      max_turns: 2
      auto_casts:
        nps:
          - {np: 3}
```

- `servant` と `np` は現在の前衛枠で、左から1〜3。交代後は交代先の前衛に適用する。同じスキル枠や宝具枠をリスト内で重複指定できない。
- `if_enemy_target` は敵枠1〜3。指定した敵が表示され、戦闘画面でその敵が選択されていると確認できたときに候補になる。省略した場合は敵の選択状態を条件にしない。
- 明示した敵指定、スキル、交代の後に、自動スキルを YAML 順で確認する。使用可能と認識したスキルだけを押し、使用済みを確認してから次へ進む。明示済みのスキル枠は除外する。
- カード画面で明示した宝具をすべて確認してから、自動の候補を使用可能なものから YAML 順で追加する。明示済みの宝具枠は除外する。`cards_before_np` と明示宝具を含めて3枚の範囲に収める。選択を始めた後は宝具の追加や入れ替えを行わない。
- 自動発動を指定した1ターン目で中断した場合は、戦闘を手動で解決する。
- スキル・宝具と敵枠の手本は `fgo check` と実行前の手本検査で確認する。手本の種類は明示操作と共通。

FGA は編成上のサーヴァントを追跡し、Wave ごとの条件でスキルと宝具を繰り返す。`Danger` は強敵の選択状態を使う。Rust の設定はターンごとに前衛枠を指定し、敵条件ではその枠の選択表示を確認する。 [FGA のスキル反復](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/SkillSpam.kt) [FGA の宝具反復](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/Card.kt) [FGA の危険判定](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/Caster.kt)

`cargo test --locked --test auto_casts --test battle --test catalog --test fallback` で、発動条件、使用済みの確認、追撃上限、必須宝具の不足を検査する。研鑽戦Ⅵの保存PNGでは、条件付きスキル1回と使用済みの認識を確認した。別のカード画面列で攻撃、明示宝具、自動宝具、通常カードの順に予定操作を確認した。実機でのタップと連続周回は未検証。
