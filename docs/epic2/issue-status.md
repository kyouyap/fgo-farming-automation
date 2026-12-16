# Epic #2 の再開記録

2026年12月16日 23時 JST 時点。比較元は FGA `972ff4c`。対象は [親と子17件](acceptance.md)。
[受け入れ条件ごとの監査](audit.md)を別に行った。[機能単位の対応表](features.tsv) は行の全条件が揃った段階を記録する。
下表の検証欄は各Issueの一部で確認できた範囲。実機検証済み・完了に達した行はない。
実際の出撃、召喚、強化、受け取り、回復の許可は今回の開発に含まれない。

| Issue | 実装・検査した範囲 | 次に必要な確認 |
|---|---|---|
| #1 | [複数Wave再生](../../tests/data/offline_replay.py)、研鑽戦Ⅵの連続出撃、[分岐別の編成選択](party-selection.md)、[一覧の行と開始確認](flow.md) | 別クエストの実際の連続画像を揃える。3 Waveの一部は合成 |
| #3 | [上流346ファイル](source-map.tsv)・[34機能](features.tsv)・[113設定](settings-coverage.tsv)・[速度](performance.md)・[素材利用条件](notices.md) | 抽出した挙動差を解消し、最終版の比較を再計測 |
| #4 | [座標変換](point-scale.md)、[余白](canvas.md)、[倍率、移動、切断、Mission Controlの模擬MCP](../../tests/data/offline_mcp.py) | 実機で復帰後の操作回数を確認 |
| #5 | [類似度の調整](similarity.md)、[新旧の認識比較](recognition.tsv)、[保存PNG・読み取り専用ミラーの起動画面推定](mode-detect.md) | 日本版の未収集画面、重なりと複数言語を検証 |
| #6 | [サポート画像登録](mode-detect.md)、[AP・在庫の読取範囲と手本編集](template-editor.md)、[詳細画面の顔照合](servant-details.md) | 実際の交代・変身後の詳細画面を検証 |
| #7 | [候補集合・FGA画像・初回の手動選択と承認見送りからの再開](preferred.md)、[空一覧・クラス切替](class-tabs.md)、[礼装](ce-options.md)、[絆効果](bond-ce-effect.md)、冠位一覧の保存画像 | 手動選択、候補消失、スクロールを実際の連続画面で確認 |
| #8 | [毎ターンの敵選択](auto-target.md)、[戦術取込](import-turns.md)、[選択式スキル](skill-choice.md)、[手札](servant-priority.md)、[チェイン](chains.md)、[詳細の宝具色](servant-details.md)、[シャッフル](shuffle.md)、[反復](auto-casts.md)、[令呪NP](command-spell.md) | [変身](transform.md)の手本と別の連続画面、複数対象の実機ダイアログ遷移 |
| #9 | [素材の候補登録](material-gui.md)、[戦利品と保存範囲](loot.md)、[小さい画面の補正](calibrated-loot.md)、[結果・中断](flow.md)、[周回後の停止](stop-after.md) | 日本版の複数ページと撤退遷移を収集 |
| #10 | [予算と再開](../../tests/journal.rs)、[りんごの回復](refill-pages.md)、[聖晶石の個別承認](quartz.md)、[上限のテスト](../../tests/recovery.rs) | 青銅・黄金・聖晶石の確認画面と初回回復後の遷移を検証 |
| #11 | 無料・通常の回数、枚数、ポイント上限。中国版の画面識別と模擬操作 | [日本版トップ](friend-points-jp.md)は公式画像で識別済み。確認画面の空き枠、召喚前後の残高、演出 |
| #12 | [通貨・回数・箱数・切替後の抽選条件、満杯からの移動と停止](panels.md) | 実イベントの全遷移とリセット後の画面 |
| #13 | [金・銀混在](gift-mixed-embers.md)、[受取一覧](panels.md)の並替、上限、ページ重複、応答消失、受取結果の件数と各行の照合 | [チェック後の受取](gift-checkbox.md)を実際の一覧で検証 |
| #14 | [複数ページの素材](material-inventory.md)、経験値、大成功・極大成功、QP返還、[再臨後の復帰](ascension-return.md)、[自動選択と低QP時の最小選択](ember-selection.md) | 実画面でのページ移動と在庫の再確認 |
| #15 | [複数枠の目標](skill-goals.md)と[強化の模擬試験](panel-regression.md)でスキル枠、レベル、素材、QPを照合。一覧を読み取って目標を編集 | 日本版の対象選択、強化前後、在庫不足 |
| #16 | [候補リストと連続作成](ce-base.md)、複数ページ、同名素材、レア度、保護・装備、作成数の制限 | 同一個体の判別を日本版画面で検証し、連続作成を確認 |
| #17 | [出撃承認](gui-confirm.md)、[GUI](panel-gui.md)、[ターン履歴](turn-history.md)、[一時停止](monitor-pause.md)、[更新確認](updates.md)、[診断画像](diagnostic-frames.md)、[周回中の認識範囲](recognition-area.md)、[パネルの照合範囲](panel-regions.md)、[設定往復](../../tests/monitor_roundtrip.swift)、[サーバーの選択と手本](servers.md) | [停止した実行の照合と再開始](audit.md)を含め、署名済みの新版で権限・停止・再開と表示を照合。診断動画・APNGの実機確認が残る |
| #18 | [別のソース展開先からのビルド](../../tests/clean_checkout.sh)、[アプリ起動検査](../../tests/monitor_bundle.sh) | 別のMacで空のキャッシュからの検査は完了。[台帳移行](migration.md)の実データでの確認、全機能の実機結果と最終監査 |

## 検証を再開する手順

1. [検証記録](results.md) の対象コミットと手元の差分を確認する。機能の進捗と設定の移植率を混同しない。
2. 模擬端末用のテストと保存画像の再生を行う。テストデータは一時台帳へ書き、実機用台帳を開かない。実機に入力するテストもあるため、無条件で全テストに `--ignored` を渡さない。
3. 日本版の画面が用意できたら、まずフレンドポイント召喚のトップを読み取り専用で確認する。操作が必要な試験は消費条件と回数を示し、個別の許可を得る。以前の予算は使わない。
