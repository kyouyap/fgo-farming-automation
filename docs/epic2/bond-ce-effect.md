# 冠位サポートの絆礼装効果

通常効果を持つ冠位サポートを選ぶには、`support.grand: true` と `support.bond_ce_effect: normal` を指定します。

```yaml
support:
  grand: true
  bond_ce_effect: normal
```

分岐ごとに条件を変える場合は、共通の `support.grand: true` と各 `support.routes` の条件を指定します。

```yaml
support:
  grand: true
  servant: インドラ
  routes:
    - {label: 通常効果, min_level: 100, min_np_level: 3, bond_ce_effect: normal}
    - {label: NP50%効果, min_level: 100, min_np_level: 3, require_bond_np50: true}
```

通常効果と NP50% 効果を同じ行の必須条件にすると、設定エラーになります。分岐ごとに異なる効果を要求できます。共通の条件と分岐の条件は同じ行で判定します。指定を省略すると、従来の設定に従います。

## 照合画像を登録する

1. 通常効果のアイコンがはっきり見える冠位サポート一覧の保存 PNG を用意します。
2. ゲーム表示領域だけを 1920×1080 にそろえます。冠位行の3枠のうち、中央にある絆礼装枠の左端に表示された通常効果アイコンを中心に、35×35 ピクセルを切り出します。
3. クエストが参照する編成の手本ディレクトリに `bond-effect-normal.png` として置きます。検査では画像のサイズと照合に使える濃淡を確認します。

一覧では、登録画像と既定の通常効果アイコンが同じ行の絆礼装枠で一致した場合だけ条件を満たします。両方の効果が見える場合、アイコンが隠れている場合、未知のアイコンの場合は候補から外します。タップ直前の画面でも同じ行の効果を再確認します。先頭行への代替選択にも通常効果の条件を適用します。 [固定版 FGA の絆礼装効果の照合](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/supportSelection/CESelection.kt)
