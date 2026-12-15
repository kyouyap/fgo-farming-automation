# 変身の確認

[固定版FGAのServantTracker](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/ServantTracker.kt#L467-L502) は変身前後の顔を比較する。Rustでは誤った形態を新規登録しないよう、2形態の見本をあらかじめ用意する。

```yaml
mirrored: true
transformation_forms:
  3: {area: [362, 221, 50, 42], np_colors: [Arts, Buster]}
turns:
  - wave: 1
    actions:
      - transform: {servant: 3, slot: 3}
      - np: 3
```

- キーは前衛位置。各編成の手本ディレクトリに `details-form-3-1.png` と `details-form-3-2.png` を置く。戦闘画面のカード基準位置から697×392の範囲内の同じ場所で、2形態を識別できる顔を切り出す。上の例は左、上、幅、高さの順。別の手本では実際の場所を測る。
- `np_colors` は手本1、2に対応する色。通常の宝具手本に加えて、色を確認できる `np-3-arts.png` と `np-3-buster.png` を1920×1080基準で用意する。宝具が使える状態の画像を使い、色に特徴のある箇所を選ぶ。
- 対象選択のない前衛スキルを1回押し、同じターンと表示位置で使用済みかつ異なる形態が連続2回見えるまで待つ。両方に一致、どちらにも一致しない、変身直後の形態が不安定、宝具の色が不一致の場合は次の操作へ進まない。変身後の通常カードの顔は必要に応じて [詳細の再取得](servant-details.md) を使う。
- 前衛位置ごとの設定で、交代後の別人への自動追従や未登録の形態の学習はしない。判定途中のスキルの再送はしない。

`cargo test --test transform` は両方向の変身、旧形態の残像、位置変更、宝具色の不一致を検証する。非公開の研鑽戦Ⅵの保存画像で変身前、使用直後、別スキル後、手札の4枚を認識した。手本の作成元と一部同じ画像で、連続した実機入力の確認はまだ行っていない。

編成分岐を使う場合、同じ編成を使う全ルートと共通ターンのいずれかで `transform` を指定した前衛だけを照合する。同じ位置でも別編成には変身の手本を要求しない。編成分岐がなければ明示した前衛すべてを照合する。
