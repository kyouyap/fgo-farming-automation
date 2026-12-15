# FGA の優先サポート選択

`support.fga_preferred` を設定すると、条件を満たした表示行のうち一番上を選びます。候補名を並べた順番は選択順に影響しません。分岐を併用する場合は、選ばれた行の中で最初に一致した分岐を使います。設定を省略した YAML には従来の優先順を適用します。 [FGA の選択処理](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/supportSelection/PreferredSupportSelection.kt)

```yaml
support:
  mode: preferred
  friends_only: true
  fga_preferred:
    servants: [caster_a, caster_b]
    friend_names: [player_a, player_b]
  preferred_ces:
    - {ce: イベント礼装, mlb: true}
    - {ce: 経験値礼装}
```

`servants` は顔画像、`friend_names` はプレイヤー名画像の登録名です。「サポート画像を登録…」で保存します。同じ対象に複数の再臨やロック表示がある場合は、同じ登録名にそれぞれの画像を保存します。顔、名前、礼装と既存のレベル・スキルなどの条件を同じ行で確認します。候補の切り抜きが複数の登録名に一致した場合、選択条件を満たしたとは扱いません。 [画像登録手順](../../README.md#画像を登録する) [FGA の名前照合](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/supportSelection/FriendSelection.kt)

`friends_only: true` のときは、フレンド、ゲスト、フォローのいずれか1種類の表示を確認します。そのうえで `friend_names` があれば登録名を照合します。ゲストとフォローの画像には既存の `guest.png` と `follow.png` を使います。出撃確認を省いた無制限の冠位分岐では、フレンドの表示が必要です。`friends_only` を省略すると名前による絞り込みは行いません。 [FGA の表示照合](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/supportSelection/SupportFriendChecker.kt)

サーヴァントまたは共通の礼装候補を指定します。共通の `ce` と `preferred_ces` を省略する場合は、`fga_preferred.equipped_ces: [イベント礼装, 経験値礼装]` のように装備を確認できる礼装を登録します。どれかの画像が通常礼装枠に一致した行だけが対象です。未登録の礼装や空欄の表示を読み取れなかった行は選択しません。礼装名と画像の登録方法は従来の礼装候補と共通です。 [礼装候補](ce-options.md) [FGA の礼装照合](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/supportSelection/CESelection.kt)

一覧の更新上限と代替選択は既存の設定に従います。先頭行への代替選択でも、指定した名前と `equipped_ces` の照合が必要です。
