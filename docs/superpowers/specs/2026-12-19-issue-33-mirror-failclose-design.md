# Issue #33 画面取得・倍率・切断時の入力防止の検証 設計

- 状態: 自律判断（人間未レビュー）
- 日付: 2026-12-19
- 対象: [#33](https://github.com/kyouyap/fgo-farming-automation/issues/33)（Epic #20 の子Issue）
- base: `c481cb1b127404582ae5bf13250ec58dd303187b`
- 経路: 重量経路（high-risk）。送信直前の画面・ウインドウ再照合と入力保留の安全装置を検証対象にするため

## 目的

標準入力と高速入力（`mirror-fast`）を同じ安全条件で比べ、次を保存画像・模擬MCPで確かめる。

1. 同じ保存フレームと手本で倍率（等倍／Retina）を変えても、同じ操作対象とウインドウ座標を選ぶ。
2. 認識競合、不鮮明な桁、古いフレーム、接続断、確認前後の不一致では入力しない。送信済みの入力を再送しない。
3. 高速入力でも 1・2 の条件を省かない。

既存の検証で満たしている条件と、テストが欠けている条件を区別する。欠けている fail-closed 条件はテストを追加し、テストで見つかった欠陥は修正する。

## 対象外

- 実機（iPhoneミラーリング）への入力、`--ignored` 付きの実機テスト、OS権限の変更。
- 認識処理（`src/native_vision`）の精度改善。認識競合・不鮮明な桁は既存テストの所在を確認するだけにする。
- 送信直前の照合ロジック（`src/mirror.rs`）の変更。テストで欠陥が見つかった場合だけ修正する。
- 台帳（SQLite）の再開・精算。結果不明の入力を再起動後に扱う処理は既存の台帳テストの範囲とする。

## 前提となる仕組み

- 高速入力は `.local/mirroir-mcp-fast` があり、`FGO_STOCK_MIRROR` が未設定で、入力を許可した実行だけで選ばれる（`Mirror::open`）。CLI側の差は、照合済みの定型タップに `fgo_skip_report: true` を付けること（`CheckedIntent::report_mode`）だけ。定型タップ（`optional_report`）になるのは、`capture_origins` を持つ補正済みミラー（`mirrored: true`）の操作だけ。補正なしの Pick・Start などは高速版でも引数が変わらない。サーバー側の差は、タップ後の文字認識と待機を省くこと（`scripts/mirror-fast.patch`）だけ。
- 送信直前の照合（`Mirror::send_guarded` → `CheckedIntent::verify_for_send`）は両方の入力で共通。最後の `status` でウインドウ番号・位置・寸法を比べ、新しい画像で承認時の観測値と一致を確かめてから送る。

## 既存の検証と欠けている条件

| 条件 | 標準入力の既存証跡 | 高速入力の既存証跡 | 判定 |
|---|---|---|---|
| 倍率：サポート選択 | `offline_replay.py` 等倍とRetinaで同じ (512, 297) pt | なし（座標は入力方式に依存しない） | 満たしている |
| 倍率：周回の各操作（編成確認〜連続出撃） | 等倍の8操作だけ | なし | **欠けている** |
| 倍率：補正済みミラーの各操作 | `ScrollTop` と `LootScroll` だけ単体テスト | なし | **欠けている** |
| 倍率の途中変更 | `offline_mcp.py` の `scale` | なし | 高速版が**欠けている** |
| ウインドウ移動 | `moved` | なし | 高速版が**欠けている** |
| Mission Control 後の再取得・再送なし | `recovered` | なし | 高速版が**欠けている** |
| 確認後の画面変化 | `changed-dialog`、モニターの `gui-display`・`gui-geometry` | なし | 高速版が**欠けている** |
| 接続断（送信直前の最後の status） | `recovered` は2回目のタップ後の接続断だけ | なし | **欠けている** |
| 送信結果不明（応答の喪失）で再送しない | `mock_transport_has_one_send` は実際の送信経路が使わない `CheckedIntent::deliver` だけ | なし | **欠けている** |
| 高速版の定型タップ（補正済みミラー）の送信直前照合 | 対象外（標準版は定型タップの引数を変えない） | `fast_mode_only_changes_verified_routine_taps` は `guard` と `verify_latest` の単体テストだけ。CLI・送信経路を通る結合テストはない | **欠けている** |
| 古いフレーム | `stale_capture`、`final_frame_must_match_before_send` | `fast_mode_only_changes_verified_routine_taps`（最終照合のウインドウ変更） | 満たしている |
| 認識競合 | `offline_replay.py` の曖昧なクラスタブ・手本、`servant_priority.rs`、`live_vision.rs` の矛盾するターン | 認識は入力方式と共通 | 満たしている |
| 不鮮明な桁 | `picked_row_that_lost_ocr_values_is_reread_and_never_accepted_unread`（OCRが欠けた行は読み直し、欠けたままなら送らない）、`tests/recovery.rs` の `reject_unsafe`（在庫が読めない、選択・数量が一致しない回復確認では確定しない）。`verify_ap_rejections.py` は非公開の回復画像が必要で `cargo test` に含まれない | 認識は入力方式と共通 | 満たしている |

## 比較案

### 案A：既存の模擬MCP・保存画像再生を拡張する（採用）

- `tests/data/offline_mcp.py` に `disconnected`（送信直前の最後の status が接続断）と `lost`（タップの応答だけが届かない。模擬サーバーは以後も要求を記録し続け、応答しない）を加える。
- 同じ模擬サーバーで、合成した補正済みミラー（868×440 pt、`mirrored: true`）のサポート一覧を加える。どの候補にも一致しないので、CLIは定型タップの `Scroll`（スクロールバーのタップ）を準備する。最初のタップを送る `mirrored-sent` と、送信直前に移動・接続断・一覧の変化が起きる `mirrored-moved`・`mirrored-disconnected`・`mirrored-changed` を作る。
- 同じ模擬サーバーを `.local/mirroir-mcp-fast` にも置き、標準と高速で同じシナリオを実行して、MCP要求の列・タップ引数・停止を比べる。高速側のタップ引数は、定型タップにだけ `fgo_skip_report: true` が付き、他は標準と一致することを求める。
- `tests/data/offline_replay.py` で周回の8操作をRetinaでも再生し、等倍と比べる。
- `tests/mirror.rs` に補正済みミラーの15操作を等倍と2倍で比べる単体テストを加える。
- 利点：本番コードを変えずに、実際のCLI・送信経路・認識経路をそのまま通す。既存の検証手順（`cargo test --locked`）に収まる。
- 欠点：模擬サーバーのPythonが長くなる。比較部分は別ファイル `tests/data/transport_parity.py` に分ける。

### 案B：送信経路にトランスポートの抽象を入れてRustの単体テストにする

- 利点：Pythonと子プロセスに依存しない。
- 欠点：`src/mirror.rs` の検証済みの送信経路を作り変える。2026-12-18 の設計が維持すると決めた Rust 側の E2E 修正に触れ、high-risk の変更範囲が広がる。今回の目的（欠けている条件のテスト追加）に対して過大。

### 案C：Rustで模擬MCPサーバーの実行ファイルを新設する

- 利点：Python環境がなくても動く。
- 欠点：`offline_mcp.py` と同じ模擬サーバーを二重に持つ。既存の手順と証跡が分かれる。

案Aを採る。案Bは本番の安全装置を変えずに目的を達成できないため、案Cは重複のため採らない。

## 受入条件と実装・テストの対応

| 受入条件 | 実装・テスト |
|---|---|
| 同じ保存フレームで倍率を変えても同じ操作領域を選ぶ | `replay_cli_plans_from_real_pngs_without_a_device`（`offline_replay.py`：周回8操作をRetinaでも再生し、操作・確認フレーム・座標が等倍と完全一致）。`calibrated_mirror_selects_the_same_window_point_at_one_x_and_retina`（`tests/mirror.rs`：補正済みミラーの15操作） |
| ウインドウ移動と再接続で対象を再照合する | 既存 `moving_the_window_blocks_a_prepared_tap`、`mission_control_requires_a_fresh_capture_without_resending`。追加 `disconnect_at_the_final_status_blocks_a_prepared_tap`。実機での移動・再接続は実機未検証 |
| 認識競合・不鮮明な桁・古いフレームで誤タップ0 | 既存テスト（上の表）。認識と照合は入力方式と共通 |
| 接続断・確認前後の不一致で二重送信と誤タップ0 | 追加 `disconnect_at_the_final_status_blocks_a_prepared_tap`（接続断の status の後は画像を取得せず、取得時の診断 `[MIRROR_CONNECTION]` も出ない。送信直前の照合で止まったことを示す）、`lost_tap_reply_is_never_resent`（応答のないタップを15秒の応答待ちで打ち切り、再送も再取得もしない）。既存 `changed_dialog_at_final_status_blocks_a_prepared_tap` |
| 高速化でこの条件を省かない | 追加 `fast_routine_taps_keep_the_final_check_on_a_calibrated_mirror`（補正済みミラーの定型タップ。高速版では `fgo_skip_report` 付きで1回だけ送り、移動・接続断・一覧の変化では標準と同じ位置で止まる）、`fast_transport_matches_standard_on_uncalibrated_taps`（`scale`、`moved`、`changed-dialog`、`recovered`、`disconnected` で Pick・Start が標準と完全一致）、`fast_transport_never_resends_a_lost_tap`。高速側は高速版の起動を毎回確認 |

## テストで見つかった事項

### 非ミラー経路の編成手本は取得時の画素倍率に固定される

周回8操作をRetinaで再生すると、等倍で登録した編成手本（`.local/party.png`）が一致せず、編成確認の前に「画面・編成・進行が一致しません」で停止した。`src/native_vision/classic.rs` の `party_matches` は登録手本を拡大縮小せずに照合する。README の「拡大縮小せずPNGにします」「ウインドウの大きさは手本取得時と揃えます」のとおりで、入力はせずに停止する（fail-closed）。Retinaで登録した手本なら全操作が等倍と一致する。

- 欠陥として扱わない。既存の文書化された契約どおりで、誤タップは起きない。
- 実機で使う `mirrored: true` の経路（`src/native_vision/live.rs` の `party_matches`）はゲーム領域を1920×1080へ変換してから照合する。
- 倍率に依存しない照合へ変える（例：`friend_template_height` と同様に登録時の高さを記録する）には、手本の登録契約の変更が必要。判断変更として扱い、本Issueでは行わない。follow-up候補とする。
- テストでは、等倍の手本で停止すること（誤タップ0）と、Retinaの手本で等倍と同じ操作になることの両方を固定する。

### 画面のスリープ中はモニター経由のテストが進まない（既存・環境依存）

`monitor_confirms_each_departure_and_rejects_stale_or_cancelled_prompts` は base でも失敗する。周回モニターの一時停止ゲートは `CGDisplayIsAsleep` が真の間 `DisplaySleep` として入力を止める（`src/session/monitor_pause.rs`）。検証したMacは画面がスリープ中で、`gui-approve` が確認待ちに進まず20秒で失敗した。安全装置どおりの動作で、テストを通すための回避経路は入れない。画面が点いた状態での再実行を人間に依頼する。

## レビュー後の修正（2026-12-19）

独立レビューで次の2点を指摘され、同じブランチで直した。

- `lost` の模擬サーバーがタップ直後に終了していたため、その後にCLIが再送・再取得しても記録に残らず、検証になっていなかった。応答だけを止めて要求の記録を続けるように直した。`send_guarded` に再送を一時的に入れると2回目のタップを検出して失敗することを確かめ、元に戻した。
- 高速版の比較が補正なしの Pick・Start だけで、高速版でだけ引数が変わる定型タップの経路を通っていなかった。補正済みミラーの場面を加えた。高速版で定型タップの照合を省く変更を一時的に入れると `mirrored-sent` の比較で失敗することを確かめ、元に戻した。

## 関連する既存判断

- `docs/epic2/decisions.tsv`：2026-12-15T22:27:16+09:00 #4「実機と保存PNGで判断処理を共有／送信直前の再照合も検証する」（`offline_replay.py`）。2026-12-15T15:11:00Z #17「開始時に設定と履歴を再照合」（`offline_mcp.py`）。今回はこの2つの検証手段を拡張する。判断は変えない。
- `docs/superpowers/specs/2026-12-18-fga-ui-parity-design.md`：Rust側の fail-closed 不変条件（送信前フレーム照合）と検証済みの `src/mirror.rs` を維持する。今回は本番コードを変えない。
- `docs/superpowers/specs/2026-12-14-fgo-farming-design.md`：オフライン検証の必須例「切断」「同一画像の反復」。今回の追加はこの範囲に入る。
- `docs/epic2/acceptance.md` #4、`docs/epic2/features.tsv` の #4 の3行（等倍とRetinaで同じボタン、移動・切断・再接続で再送ゼロ）。台帳の値は変えない。
- 新たな判断の記録は不要。既存判断の検証範囲を広げるだけで、判断を追加・変更しない。

## 実機未検証として残す項目

- 実機のウインドウ移動、スリープ復帰、iPhoneの再接続、別ウインドウの前面化での入力保留と再照合。
- 補正済みミラー（`mirrored: true`）の認識を等倍と2倍の実画像で比べること。手元の非公開画像が必要な `padded_window_preserves_decisions_and_offsets_all_origins` は `--ignored` のため未実行。
- 高速版サーバーの実機での応答時間と、タップ後の報告を省いたときの画面遷移の待ち。演出中の入力やスキルの二重使用がないこと。
- 最後の画面取得から送信までの瞬間的な画面変化。取得と送信は別の処理で、模擬MCPでは再現できない。
- 送信結果が不明なまま停止した後の再起動と精算。#33 ではテストを追加しない（台帳テストの範囲）。
