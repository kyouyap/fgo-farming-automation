# サポートの優先礼装

`support.preferred_ces` に、選択条件として使う礼装を並べます。先頭の候補を優先する設定ではありません。条件に合う行の選択順は既存の一覧順や `support.routes` の順序に従います。

```yaml
support:
  grand: true
  preferred_ces:
    - {ce: カルデア・ティータイム, mlb: true}
    - {ce: ベラ・リザ}
  require_both_normal_and_reward_match: true
```

- `ce` には `.local/catalog.json` の `ces` に登録した名前を指定します。編成の手本ディレクトリに候補ごとの `ce-ID.png` が必要です。
- `mlb: true` は、その枠の礼装の最大解放マークを確認できた場合に一致します。省略または `false` の場合は、解放状態を問わず礼装名を照合します。
- 通常の行では通常枠を確認します。冠位の行では通常枠と報酬枠のうち、どちらか一方が候補に一致すれば選択条件を満たします。
- `require_both_normal_and_reward_match: true` には `grand: true` と候補が必要です。通常枠と報酬枠がそれぞれ候補に一致する必要があります。両枠で異なる候補を使えます。絆礼装枠は既存の `require_bond_np50` で別に確認します。

## 分岐と既存の設定

`support.routes` の各項目にも `preferred_ces` と `require_both_normal_and_reward_match` を指定できます。分岐固有の条件は、共通の条件と同じ行で満たす必要があります。分岐の両枠条件にも共通設定の `grand: true` が必要です。

既存の `ce`、`mlb`、`reward_ce`、`reward_mlb`、分岐の `mlb_ce` はそのまま使えます。指定した既存条件もすべて確認します。`fallback: first` に切り替わった場合も、新しい優先礼装の条件を確認します。

各枠で1種類だけ確認できた礼装を使います。照合できない枠は条件を満たしません。同じ枠で候補が複数一致した場合は停止します。タップ前に取得した別の画面でも、同じ行で礼装と読み取った最大解放マークが一致することを確認します。 [固定版 FGA の通常・報酬枠の照合](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/supportSelection/CESelection.kt)
