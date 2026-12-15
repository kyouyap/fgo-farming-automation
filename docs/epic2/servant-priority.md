# 通常カードのサーヴァント優先順

ミラーリングの戦闘手順で `servant_priority` を指定すると、通常カードを指定した前衛の順に選びます。数値の `1`〜`3` は現在の左・中央・右の枠を指します。`{actor: reserve}` は登録したサーヴァントを指し、そのサーヴァントの表示位置が交代で変わっても追従します。

```yaml
mirrored: true
servant_priority: [3, 1]
wave_cards:
  2: {servant_priority: [{actor: reserve}, 1]}
turns:
  - {wave: 1, actions: [{np: 3}]}
  - wave: 2
    actions: [{np: 1}]
    if_enemies_remain: {max_turns: 1, servant_priority: []}
```

ターンまたは追撃、Wave、クエストの順に、その項目の指定を探します。`servant_priority: []` はその範囲で前衛の優先順を無効にします。従来の `card_owner_priority` は、適用範囲に `servant_priority` の指定がない場合に使います。

優先順に含まれる前衛の通常カードは、前衛、`card_priority`、画面の左から右の順で比較します。優先順に含まれない前衛のカードは画面上の順で後ろに続きます。チェインや並べ替えが有効な場合は、それぞれの条件も適用します。宝具の指定順は YAML に従います。 [固定版 FGA のカード順](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/FaceCardPriority.kt)

## 画像を登録する

- 各編成の手本フォルダに前衛3人の `card-owner-1-name.png` と `card-owner-1-face.png` から `card-owner-3-name.png` と `card-owner-3-face.png` までを登録します。交代で入るサーヴァントには4〜6の空いた番号で同じ2枚を追加します。名札と顔の番号を揃えます。手本の番号は登録時の番号です。戦闘中は名札と顔を現在の枠に照合します。 [画像の切り出し](shuffle.md)
- 名前で指定する場合は、識別子ごとに `cast-actor-reserve.png` のような名札を追加します。識別子は半角小文字・数字・ハイフンで1〜64文字です。交代後の戦闘で表示する82×12の名札を使います。 [名札の位置](auto-casts.md)
- `servant_details` を設定した編成では、顔の照合にそのターンの INFO 画像を使います。交代後の前衛3人を識別できる手本が必要です。 [INFO の設定](servant-details.md)

通常カードの色や所属を確認できない場合や、名前と枠の指定が同じ前衛を重複して指した場合は、カードを選ぶ前に停止します。封印・睡眠・行動不能の表示を照合できたカードは候補から外します。前衛3人の顔と名札の組が確認できる手本と画面が必要です。指定した名前が前衛にいないと判断するには、現在の3人すべてを確認する必要があります。照合対象は各Waveやターンの `servant_priority` と自動発動の `when.actor` で指定した名前です。その名前が照合できず、前衛の名札にも未確認がある場合は停止します。選択を始めたら、まだ選んでいない予定カードの所属と名前の対応を取り直し、変化があれば停止します。

## 使用不可マークの倍率

封印・睡眠・スタンの手本は、固定版 Mash に合わせて画面幅1920pxを基準にします。倍率は封印が1.75倍、睡眠が0.75倍、スタンが1.875倍です。これを幅697pxの照合画像へ換算します。たとえば Arts 封印の37×33pxの手本は、従来の10×9pxから24×21pxに、スタンの33×38pxの手本は9×10pxから22×26pxになります。睡眠の手本は13×13pxのままです。照合には透過マスクを使い、各カード枠内をしきい値0.70で検査します。 [固定版 Mash の倍率](https://github.com/ZaiZheTingDun/mash-app/blob/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/sidecar/cv-code/mash_cv/core/matching.py)

固定版の中国版画像では、封印の画像で2・4枠、睡眠とスタンを含む画像で1・2・4枠を使用不可と判定しました。中国版の強化効果・クリティカル表示の画像と日本版の通常カード画像各2枚では、使用不可の枠はありませんでした。対象は保存画像での照合です。 [固定版 Mash の画像テスト](https://github.com/ZaiZheTingDun/mash-app/blob/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/sidecar/cv-code/tests/battle/test_cards.py)
