# 周回の入力間隔

CLIとモニターの設定エディタは同じYAMLを使う。FGA 972ff4c の PrefsCore にある待機倍率、スキル後、ターン前、カード前、交代後の待機を参照し、未指定の値は従来のミラーリングの間隔とした。

```yaml
timing:
  wait_percent: 100
  before_turn_ms: 450
  before_cards_ms: 1600
  after_swap_ms: 450
  card_ms: 100
  scroll_ms: 1200
  skip_skill: true
  skip_clear: true
```

時間は0〜5000ミリ秒、倍率は25〜300パーセント。倍率を掛けて1ミリ秒単位で切り上げる。各ターンの最初の戦闘操作前、攻撃ボタン後、交代決定後、宝具・通常カード後、スクロール後にそれぞれ適用する。倍率はほかの操作後の待機にも適用する。画面判定の期限、APの待機上限と再試行回数は変えない。

ミラーで `skip_skill` が有効なときはスキル直後から演出を確認する。無効時は `skill_ms` を追加するとマスター・サーヴァント共通で変更できる。未指定ではマスター2300ms、サーヴァント100ms。環境変数 `FGO_NO_SKILL_SKIP`、`FGO_NO_CLEAR_SKIP` は設定より優先して演出タップを無効にする。短い間隔でも次の入力には画面照合が必要。入力後の待機は最大100msごとに手動停止を確認する。

## レイドの各ターンで追加待機する

必要な周回設定の `timing` に秒数を指定します。範囲は0〜60秒で、未指定時は0秒です。

```yaml
timing:
  raid_turn_delay_secs: 3
```

Waveとターンを確認し、そのターンの最初の戦闘操作の前に指定秒数だけ待ちます。待機中は100msごとに停止を確認します。待機後に新しい画像を取得し、操作の条件を照合します。同じ出撃の同じWaveとターンでは待機は1回です。

秒数は `wait_percent` を掛けない実時間です。FGAはレイド用の追加待機を有効にしたとき、ターン開始処理からスキル処理までの間に待機します。[固定版FGAのBattle.kt](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/scripts/src/main/java/io/github/fate_grand_automata/scripts/modules/Battle.kt#L64-L76)

`before_turn_ms` は同じ出撃・Wave・ターンで1回だけ適用する。マスタースキル後の戦闘画面再照合では繰り返さない。レイド待機と併用する場合、例として450ミリ秒に25%を掛けた113ミリ秒と、レイド待機1秒の合計は1113ミリ秒となる。
