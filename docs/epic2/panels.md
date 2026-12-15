# 周回外の確認画面

[合成した受取画面の設定例](../../tests/data/gift-panel.yaml) はテスト専用。実際の画像やユーザーの許可は含まない。

- 保存PNGでは `review-actions YAML --frames --journal 一時ファイル` を使う。YAMLに `policy`、`profile` と `observations` を置く。各観測は `receipt`、`before`、`recheck` と任意の `result` を持つ。画像はYAMLの位置を基準に読む。
- ミラーでは `panel-action YAML` を使う。観測の代わりに、予算を共有する固定の `job` を指定する。入力は送らない。読めた条件、予定の累計、1回の操作に結びついた照合値を返す。すでに予約があれば、結果を2回読み、一致した場合に台帳を確定する。
- 実機操作に別途同意がある場合に限り、同じYAMLに `--approve-once` とその照合値を渡す。確認画面を3回比較し、送信前に予約を保存する。予約後に通信が切れたときは、結果を確認するまで同じ操作を送らない。送信前にウィンドウが変わった場合も未確定になる。手動での未確定記録の解決は未実装。
- 実行用は `.local/actions/<job>.sqlite3`。設定と画像を固定し、オフライン照合からの書込みを拒否する。別のjobは独立予算。未確定の記録がある間は別のjobも開始できない。周回用の台帳は開かない。

画像はウィンドウ全体を基準にする。`size` は登録時の幅と高さ。`rect` は左、上、幅、高さ。タイトル、ボタン、各条件を別々に照合する。異なる縦横比や候補の重複では停止する。各モードに必要な条件は [Screen](../../src/actions.rs)、結果の照合は [Reading](../../src/native_vision/panel.rs) を参照する。複数画面に分かれた条件の引継ぎや連続実行は未対応。

### フレンドポイントの無料枠

`allow_daily_free` は既定で無効。無料枠だけを許可するなら、`mode: friend_points` の設定で `max_points: 0` と `allow_daily_free: true` を指定する。無料分も `max_draws` に含める。確認画面は `daily_free` とし、`free: true`、召喚先 `pool`、回数 `draws`、空き `free_slots` がすべて必要。結果画面は `daily_free_result` で同じ召喚先と回数に加え `claimed: true` を確認する。1つのjobで無料枠を利用できるのは1回。日付をまたいでも自動で予算を更新しない。ゲーム画面での表示と一致するかは未検証。
