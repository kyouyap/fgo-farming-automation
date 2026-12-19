# Issue #25 Fine-Tune と録画・デバッグの実効値を設定画面で区別する 設計

- 状態: 自律判断（人間未レビュー）。`resolve-epic` から委譲された重量経路（architectural + high-risk）で、比較案の評価と採用は実装エージェントが行った。人間の承認は受けていない。
- Epic: #20 / Issue: #25 / base: `c481cb1`
- 関連する既存設計: `docs/superpowers/specs/2026-12-18-fga-ui-parity-design.md` 3.5節・4.1節・5.4節、`docs/superpowers/plans/2026-12-18-fga-ui-parity.md` Task 4
- 関連資料: `docs/epic2/{similarity,timing,canvas,diagnostic-frames}.md`、`docs/epic2/settings-coverage.tsv`（minSimilarity〜gameOffsetBottom、recordScreen、debugMode の各行）
- `docs/epic2/decisions.tsv`: 直接対応する既存行はない。本設計の判断を1行追加する。

## 1. 目的

FGA互換の設定画面（More Options / Fine-Tune）に表示している値と、生成YAMLと、Rustエンジンが実際に使う判定値・待機・座標を一致させる。一致させられない値は「有効」と表示せず、無効化して理由を示すか、生成時に明示的に拒否する。

現状の不一致（base `c481cb1` の調査結果）:

| 項目 | 画面 | 生成YAML | エンジンの実効値 |
|---|---|---|---|
| 類似度5項目 | FGA既定値（80/70/85/70/80）と50〜99% | FGA既定値と異なるときだけ `clamp(50,99)` して出力 | `max(対象ごとの既定, minimum, 個別値)`。対象ごとの既定は70〜98.5%で、画面の値はほとんど効かない。`minimum` を79→80→81と上げると、凸判定の下限が79→70→81と逆転する |
| `npCardTypeSimilarity` | 類似度の数値 | 70以外で出力 | 出力しただけで宝具色の照合が有効になり、手本 `np-N-*.png` が必須になる。数値は95/97%未満なら効かない |
| 待機5項目 | FGA既定値（スキル後500、ターン前500、カード前2000、交代後1000、タップ後300、スワイプ後700） | FGA既定値と異なるときだけ出力 | 未出力時はエンジン既定（スキル後: マスター2300/サーヴァント100、ターン前450、カード前1600、交代後450、タップ後0、スワイプ後0）。画面の表示値と異なる |
| タップ長・タップ遅延・スワイプ時間・スワイプ倍率・新Wave認識 | 編集可能なステッパー | 出力しない | 実行に効かない（注記はあるが編集でき、区別が弱い） |
| ゲーム領域（自動/カスタム、余白4値） | カスタム時に4値を編集できる | 出力しない。ベースYAMLの `mirror_canvas` をそのまま継承 | 4値は効かない |
| 画面録画 `recordScreen` | トグルのみ | `record_screen: true` | 戦闘のみ・最初の60秒・320×180・毎秒最大4枚。画面に範囲の説明がない |
| デバッグ表示 `debugMode` | トグル | 出力しない | `setDebugBoxes` の呼び出し元がなく、何も表示されない |

## 2. 対象外・アンチゴール

- 対象外: 類似度の判定方式そのもの（`similarity` を既定より緩める機能）、エンジンの待機既定値の変更、`record_window`・`record_scope` のGUI選択、`diagnostic_frames` のGUI化、周回外パネル（`profile.mirror_canvas`・`profile.gestures`）、Android FGA の prefs JSON 取込（現在も無い）。
- 対象外: `@recognition-area` 状態行（`src/session/recognition_area.rs`）の出力条件。モニターから起動した周回で常に48 KiB以内の状態行として出力され、旧モニターの「周回中の認識範囲…」ウィンドウと farm-status が使う。`debugMode` はこの出力を増減させない（4.5節）。
- アンチゴール: 既存ユーザーの実効値を黙って変えること。保存値の移行は「移行前に生成されていたYAMLと同じ実効値」を保つ。
- アンチゴール: 画面・生成・判定のどれか一つだけを直して、別の層との不一致を残すこと。
- アンチゴール: 兄弟 #33 の担当（`src/mirror.rs`、`src/native_vision`、`tests/mirror.rs`）を編集すること。本設計はこれらを読むだけで、編集しない。

## 3. 比較案

### 案A: Swift側に契約表を持つ

Swift に「エンジン既定値・対象ごとの下限・範囲」の表を持ち、画面表示とYAML生成を Swift で計算する。Rust 側は既存の `fgo check` で検証し、Swift のテストが出力したYAMLを Rust テストが読み直して照合する（`FGA_TEST_CARD_YAML` と同じ方式）。

- 利点: 画面は同期計算で、サブプロセス不要。
- 欠点: エンジン既定値・下限の表が Swift と Rust の二重管理になる。`mirror_canvas` の妥当性（縦横比・高さ330〜1320）も Swift に再実装が要る。Rust の既定値が変わっても、`monitor_offline.sh` を通すまで Swift 表示のずれを検出できない。

### 案B: Rust アダプタが生成と実効値の報告を一手に担う（採用）

既存の `fgo fga-loot-policy` と同じく、モニターの設定値を stdin JSON で受け取る `fgo fga-fine-tune` を追加する。Rust が (1) YAML断片を生成し、(2) その断片をエンジンの型（`Similarity`・`Timing`・`MirrorCanvas`・`RecordWindow`/`RecordScope`）で読み直し、(3) 読み直した値から実効値の報告と拒否理由を返す。Swift はコンパイル時に断片を周回YAMLへ埋め込み、設定画面は同じアダプタの報告を表示する。

- 利点: 生成・検証・報告がすべて Rust のエンジン型を通り、二重管理がない。報告は「生成した断片を読み直した結果」から作るので、表示と判定値が構造的に一致する。`MirrorCanvas::resolve` などエンジンの検証をそのまま使える。
- 欠点: 設定画面がサブプロセスを呼ぶ（バックグラウンドで実行し、失敗時は「実効値を確認できません」と表示する）。対象ごとの既定下限は呼び出し箇所のリテラル（`src/native_vision/*.rs`）にあり、報告用の表と一致させる仕組みが要る → 呼び出し箇所のソースを読む固定テスト（4.2節）で照合する。#33 の担当ファイルを編集せずに済む。

### 案C: 実効値の表示だけを足し、生成方式は変えない

現行の「FGA既定値と異なれば出力」を残し、画面に注記だけ足す。

- 欠点: 類似度の逆転（79→80→81）や「既定値の表示と実効値の不一致」が残り、受入条件1を満たせない。不採用。

採用理由: 受入条件1は「画面表示→生成→判定値が一致するか明示的に拒否される」で、案Bはこの3段を一つの経路（生成断片→エンジン型→報告）に通せる。案Aは同じ保証のために表の二重管理と追加の照合が必要になる。

## 4. 設計

### 4.1 区分

設定画面で各項目に次のいずれかのラベルを付ける。

| ラベル | 意味 | 画面の扱い |
|---|---|---|
| 実行に効く | 生成YAMLに出力され、エンジンの判定・待機・座標が変わる | 編集可。報告の実効値を併記 |
| 効果なし | 実行に効く項目だが、現在の値はエンジンの既定より緩く、実効値が変わらない | 編集可。「有効」とは表示しない |
| 互換保存のみ | macOSに相当機能がなく、値は prefs.json に保存するだけ | 無効化（編集不可）。理由を表示 |
| OS置換 | macOS・iPhoneミラーリング・mirroir-mcp の固定動作で置き換わる | 無効化（編集不可）。置き換え先を表示 |
| 非対応 | 今の状態では適用できない（キャリブレーションなし、範囲外、縦横比不正） | 該当入力を無効化、または生成時に拒否。理由を表示 |
| 表示のみ | モニターの表示だけに効き、周回の判定・入力・記録には効かない | 編集可。説明を表示 |
| 参考 | 実行には使わない参照情報（カスタム領域のときのベースYAMLのキャリブレーション） | 表示のみ。実行に使う値と区別する |

項目ごとの区分:

| 設定 | 区分 | YAML |
|---|---|---|
| minSimilarity / mlbSimilarity / stageCounterSimilarity / npCardDetectionSimilarity | 未設定=エンジン既定。設定時は実行に効く／効果なし（報告で判定） | `similarity.minimum` / `mlb` / `stage_counter` / `np_card_detection` |
| npCardTypeSimilarity | 未設定=宝具色照合なし。設定時は実行に効く（宝具色照合を有効化。手本必須） | `similarity.np_card_type` |
| stageCounterNew | 互換保存のみ（Wave・ターンは登録画像で判定） | なし |
| waitMultiplier / waitBeforeTurn / waitBeforeCards / waitAfterOrderChange / servantDetailsWait / clickWaitTime / swipeWaitTime | 実行に効く | `timing.wait_percent` / `before_turn_ms` / `before_cards_ms` / `after_swap_ms` / `servant_details_wait_ms` / `gestures.tap_ms` / `gestures.swipe_ms` |
| skillDelay | 未設定=エンジン既定。設定時は実行に効く | `timing.skill_ms` |
| clickDuration | OS置換（mirroir-mcp の tap） | なし |
| swipeDuration | OS置換（スワイプは用途ごとに Rust が470msで送る） | なし |
| clickDelay | 互換保存のみ（操作種別ごとの待機と送信直前の再照合で代替） | なし |
| swipeMultiplier | 互換保存のみ（移動量はスクロールバーの照合から算出） | なし |
| gameAreaMode=自動 | 実行に効く（ベースYAMLの `mirror_canvas` を継承。なければ画像全体） | 継承した `mirror_canvas` |
| gameAreaMode=カスタム + 余白4値 | キャリブレーションがあり縦横比が有効なら実行に効く。なければ非対応 | 生成した `mirror_canvas` |
| recordScreen | 実行に効く（範囲・頻度・保存先・再生方法を表示） | `record_screen: true` |
| debugMode | 表示のみ | なし |

### 4.2 Rust: `fgo fga-fine-tune`

新規 `src/session/fine_tune.rs`。`Command::FgaFineTune` を `src/session.rs` の `Command` に追加し、stdin の JSON を読んで stdout に JSON を書く。端末・台帳・画像に触れない。

入力（`deny_unknown_fields`。数値は i64 で受け、範囲外は項目ごとに拒否する）:

```json
{
  "similarity": {"minimum": null, "mlb": null, "stage_counter": null, "np_card_type": null, "np_card_detection": null},
  "timing": {"wait_percent": 100, "skill_ms": null, "before_turn_ms": 450, "before_cards_ms": 1600,
             "after_swap_ms": 450, "servant_details_wait_ms": 500, "tap_ms": 0, "swipe_ms": 0,
             "raid_turn_delay_secs": 0},
  "game_area": null,
  "record_screen": false,
  "base_yaml": null
}
```

`game_area` は自動なら `null`、カスタムなら `{"left": L, "top": T, "right": R, "bottom": B}`。

処理:

1. 項目ごとにエンジンの型で検証する。類似度は `Similarity` の逆シリアライズ（1〜100）、待機は `Timing { 該当項目, ..Timing::default() }.validate()`（`validate` を `pub(crate)` にする）。範囲外の項目はYAMLへ出さず `rejections` に `{field, message}` を積む。
2. YAML断片を作る。
   - `similarity:` は `Some` の項目だけ出す。
   - `timing:` は `Timing::default()` と異なる項目と、`raid_turn_delay_secs > 0` のときだけ出す（`skill_ms` は `Some` のときだけ）。
   - `game_area` が `Some` のとき、`base_yaml` のトップレベル `mirror_canvas.window` を基準に `crop = [L, T, W-L-R, H-T-B]`（checked 演算）を作り、`MirrorCanvas::resolve(window)` が通れば `mirror_canvas: {window: [W, H], crop: [...]}` を出す。ベースYAMLが無い・`mirror_canvas` が無い・負になる・縦横比や高さが不正なら拒否し、断片に出さない。`game_area` が `null` のときは出さない（Swift がベースYAMLのブロックをそのまま継承する。現行どおり）。
   - `record_screen: true` は `record_screen` が真のときだけ出す。
3. 断片を、未知キーを無視する読み取り専用構造体（`mirrored`、`similarity`、`timing`、`mirror_canvas`、`record_screen`、`record_window`、`record_scope`、`diagnostic_frames` をエンジンの型で持つ）で読み直し、`timing.validate()` を通す。断片が読めないのはバグなので `Err` で終了する。
4. 読み直した値から報告を作る。カスタムでないときは `base_yaml` の `mirror_canvas` を報告の対象にする。

出力:

```json
{
  "yaml": "similarity:\n  minimum: 90\n...",
  "rejections": [{"field": "timing.wait_percent", "message": "..."}],
  "similarity": [
    {"key": "minimum", "configured": 90, "effect": "partial",
     "targets": [{"label": "登録済みサポート画像", "default_percent": 98.0, "effective_percent": 98.0}]}
  ],
  "np_color_check": false,
  "timing": {"wait_percent": 100,
             "rows": [{"key": "before_turn_ms", "label": "...", "configured_ms": 450, "effective_ms": 450}]},
  "game_area": {"source": "base", "window": [1024, 512], "crop": [76, 32, 868, 440], "margins": [76, 32, 80, 40]},
  "recording": {"enabled": false, "scope": "battle", "window": "first", "diagnostic_frames": 0, "summary": "..."}
}
```

- 類似度の対象と既定下限（`effective = accessor(default)` で計算。`minimum` は全対象の下限にもなる）:
  - `minimum`: 登録済みサポート画像 98%（`support.rs` の `MIN_SIMILARITY`）、通常・報酬礼装の識別 85%（`rows.rs`）
  - `mlb`: 礼装の最大解放マーク 70%（`rows.rs`）
  - `stage_counter`: ミラーリングのWave・ターン数字 98.5%（`mod.rs` の WAVE/TURN）、演出中のWave数字 93%・ターン数字 85%（`animation.rs`）、演出中の戦闘表示 94%、演出中のターン文字 98%、通常表示のWave文字 95%・ターン文字 90%（`controls.rs`）
  - `np_card_type`: ミラーリングの宝具カード色 95%（`cards.rs`）、サーヴァント詳細の宝具色 97%（`details.rs`）
  - `np_card_detection`: ミラーリングの宝具 86%（`cards.rs` 2箇所）、通常表示の宝具 94%（`layout.rs`）
- `effect`: 未設定は `default`。設定時は「その項目を外した場合」と比べて実効値が上がる対象を数える（`minimum` は全対象、他の項目はその項目の対象）。0なら `none`、数えた対象すべてなら `all`、それ以外は `partial`。例: `minimum: 80` は凸判定を70→80に上げるので `none` ではない。`minimum: 90, mlb: 50` の `mlb` は外しても実効値が変わらないので `none`。
- `np_color_check` は `similarity.checks_np_type()`。真のとき、手本 `np-N-arts/buster/quick.png` が必要（手本が無ければ `fgo check`（catalog 登録時）と `fgo run` が既存の catalog 検査で拒否する）。
- 待機の行: 全体倍率、ターン開始前、攻撃ボタン後、交代決定後、サーヴァント詳細を開いた後、スキル後（未設定時はマスター2300ms・サーヴァント100msの2行。演出スキップ有効時は演出確認後すぐ進むことを `label` に書く）、タップ後の追加、スワイプ後の追加。`effective_ms = Timing::scaled(configured or 既定)`。
- 録画の `summary` は `src/session/recording/screen.rs` の定数（320×180、250ms間隔=毎秒4枚、240枚=60秒、全画面は1分ごと最大60ファイル）を `pub(crate)` にして組み立てる。

既定下限の固定テスト: 報告用の表の各既定値が、呼び出し箇所のソースに同じリテラルで書かれていること（例: `src/native_vision/cards.rs` が `similarity.np_card_type(0.95)` を1回含む）と、`src/` 全体の `similarity.{minimum,mlb,stage_counter,np_card_type,np_card_detection}(` 呼び出し数（`config.rs` と `fine_tune.rs` を除く）が表の総数と一致することを、テスト実行時にファイルを読んで確かめる。スキル後待機の既定（`timing.skill_ms.unwrap_or(2300)` と `.unwrap_or(if r.q.mirrored { 100 } else { 450 })`）も `src/session.rs` を読んで照合する。呼び出し箇所を定数へ置き換えないのは、#33 の担当ファイルと base に残る `cargo fmt` の差分を編集しないため。

### 4.3 Rust: 録画の生成を関数に切り出す

`src/session.rs` の周回開始時（`diagnostic_frames > 0` と `record_screen` の分岐）を `src/session/recording.rs` の `pub(super) fn opted_in(q: &Quest, root: &Path) -> (Option<Recorder>, Option<ScreenMovie>)` に移す。OFF のとき両方 `None` で、ファイル・ディレクトリを作らないことをテストする。ON（戦闘・最初の60秒）のとき `ScreenMovie` を返し、確認済み画像が無いまま終了するとファイルを作らないことをテストする。取得範囲と APNG の再生可否は既存の `screen.rs` のテスト（`clip_contains_only_confirmed_game_crops_and_blank_gaps` ほか）が 320×180・フレーム数・遅延をデコードして確かめている。

### 4.4 Swift: 保存値の移行と生成

`FgaFineTunePrefs`（`scripts/monitor/FgaModels.swift`）:

- 類似度5項目と `skillDelay` を `Int?` にする（`nil` = エンジン既定）。
- 待機の既定値をエンジン既定に合わせる: `waitBeforeTurn` 450、`waitBeforeCards` 1600、`waitAfterOrderChange` 450、`clickWaitTime` 0、`swipeWaitTime` 0（`waitMultiplier` 100・`servantDetailsWait` 500 は既に一致）。
- `Codable` を手書きし、`contract`（現行 2）を保存する。`contract` の無い旧 prefs.json を読むときだけ、旧既定値を移行する: 類似度 80/70/85/70/80 → `nil`、`skillDelay` 500 → `nil`、`waitBeforeTurn` 500 → 450、`waitBeforeCards` 2000 → 1600、`waitAfterOrderChange` 1000 → 450、`clickWaitTime` 300 → 0、`swipeWaitTime` 700 → 0。旧版はこれらの値をYAMLへ出さずエンジン既定で動いていたので、移行後も実効値は変わらない。`gameAreaMode` がカスタムでも旧版は余白をYAMLへ出さずベースYAMLの `mirror_canvas` を継承していたため、移行時は自動に戻し、余白4値は保持する（カスタムを選び直すと適用される）。それ以外の値は旧版で出力されていたため、そのまま残す。キーの欠落は既定値で補う（従来は欠落で prefs 全体が既定に戻っていた）。
- 「Fine-Tune をすべてデフォルトに戻す」は新しい既定（エンジン既定）に戻す。

`FgaYamlCompiler.compileBattleYAML`:

- 自前の `similarity:`・`timing:`・`record_screen` 出力を削除し、`fgo fga-fine-tune` を呼んで返った `yaml` を埋め込む（`raid_turn_delay_secs` は周回設定の `addRaidTurnDelay` と秒数から渡す）。
- `rejections` が空でなければ `.gated`（新しい `Kind.fineTuneRejected`。title は項目名、detail は message）。
- カスタム領域のときはベースYAMLの `mirror_canvas` を継承しない（アダプタの出力を使う）。自動のときは現行どおり継承する。
- アダプタの呼び出しは新規 `scripts/monitor/FgaFineTune.swift` の `FgaFineTuneAdapter`（要求・応答の型、`fgo` の起動、応答のデコード）に置き、設定画面と共用する。

### 4.5 Swift: 設定画面とデバッグ表示

- `FgaFineTuneView`: 各行に区分ラベルと報告の実効値を表示する。類似度と `skillDelay` は「上書き」トグル＋ステッパー（トグル OFF は `nil`）。互換保存のみ・OS置換の行は `.disabled(true)` にして理由を表示する。ゲーム領域は、選択中の周回設定（`selectedBattleConfigForCurrentServer()`）のベースYAMLの `mirror_canvas` と、そこから求めた余白4値を表示する。キャリブレーションが無ければカスタムの余白入力を無効化して理由を表示し、「現在のキャリブレーションから読み込む」で余白4値を初期化できる。拒否された値は赤字で「適用不可: 理由」を表示する。報告はバックグラウンドで `FgaFineTuneAdapter` を呼んで取得し、失敗時は「実効値を確認できません（fgo を確認してください）」と表示し、どの行も「有効」と表示しない。
- `FgaMoreOptionsView`: `recordScreen` の下に報告の `recording.summary`（対象・頻度・保存先・再生方法）を表示する。`debugMode` に「表示のみ。周回中の認識範囲をミラーリング上に枠で表示し、画像・ログの保存は増えません」と表示する。Fine-Tune への導線の要約行は `nil` を「既定」と表示する。
- デバッグ表示の接続: `FgaAppCoordinator.handleUpdatedSnapshot` で、`prefs.debugMode` が真かつ `FarmRecognitionDisplay.current` が `.visible(area, _)` のときだけ、`area.regions` と `area.checks` から `FgaDebugBox` を作って `overlay.setDebugBoxes` に渡す。偽なら空配列を渡す。変換は `FgaOverlayController.swift` の純粋関数 `FgaDebugBox.boxes(pixelWidth:regions:)` にし、座標は取得画像の幅で正規化する（`FarmRecognitionArea.position` と同じく幅の倍率を縦横に使う）。`FgaDebugOverlayView` も幅基準で描画する。

## 5. 受入条件と実装・テストの対応

| 受入条件 | 実装 | テスト |
|---|---|---|
| 最低／最高／既定／手本なしで、画面表示→生成→判定値が一致するか明示的に拒否される | 4.2 アダプタ、4.4 生成と移行、4.5 表示 | Rust `fine_tune` 単体: 最低（類似度50・倍率50・待機0）、最高（類似度99/100・倍率300・待機5000）、既定（未設定）の各要求で、生成断片を `config::parse` した周回の各アクセサ値と報告の実効値が一致。範囲外（類似度0/101、倍率24/301、待機5001、レイド61）は断片に出ず `rejections` に入る。`np_card_type` 設定で `np_color_check` が真になり `checks_np_type()` と一致。既定下限の固定テスト。Swift `FgaFineTuneTest`（新規）: 同じ最低／最高／既定の prefs から実際の `fgo fga-fine-tune` を呼び、報告の実効値（例: 基本類似度99 → サポート画像99%、倍率300・ターン前450 → 1350ms）と、画面の説明文を作る関数の出力が一致し、効果なし・拒否・互換保存のみ・OS置換の行が「有効」と表示されない。Swift `FgaYamlCompilerTest`: 生成YAMLがアダプタの `yaml` をそのまま含み `fgo check` を通る。範囲外は `.gated`。`np_card_type` を設定し手本の無い catalog で `fgo check` が `similarity.np_card_type` で拒否されること（手本なし）。Swift `FgaStoreTest`: 旧 prefs.json の移行と往復 |
| 余白4方向を変えたfixtureで同じ対象に座標が入る。適用不可能な値は無効化・説明し、保存のみの値を「有効」と表示しない | 4.2 カスタム領域、4.4、4.5 | Rust `tests/fine_tune.rs`: 左・上・右・下を個別・組合せで変えた6通り×等倍・2倍で、`fgo fga-fine-tune` が生成した `mirror_canvas` を `config::parse`→`MirrorCanvas::resolve`→`mirror::guard` に通し、サポート画面のスクロール上端とサポート行の選択のタップが余白なしの座標＋(左, 上) になり、右・下は影響しない。`FGA_TEST_FINE_TUNE_YAML` があれば Swift が生成した周回YAMLでも同じ照合を行う。Rust 単体: キャリブレーションなし・縦横比不正・余白が窓を超える場合は拒否。Swift: カスタム＋ベースなしで `.gated`、有効な余白で生成YAMLに `mirror_canvas` が入りベースのブロックを継承しない。互換保存のみ・OS置換の区分は Swift の区分表のテストで、実行に効く区分を持たないことを確認 |
| 録画・デバッグOFF時に動作上不要な記録を作らず、ON時は取得範囲と再生可否をテストする | 4.3、4.4、4.5 | Rust `recording::opted_in`: OFF で `None`・ファイルなし、ON で戦闘・最初の60秒、画像なしで終了してもファイルなし。範囲と再生可否は既存 `screen.rs` テスト。報告の `recording` が OFF/ON で正しい。Swift: OFF の生成YAMLに `record_screen`・`record_window`・`record_scope`・`diagnostic_frames` が無く、ON は `record_screen: true` のみ。`FgaOverlayLogicTest`: `debugMode` OFF（空配列）でパネルを出さず、ON で認識範囲の枠が幅基準で正規化される |

## 6. 判断変更（人間承認待ち）

1. `2026-12-18-fga-ui-parity-design.md` 3.5節は「`gameOffsetLeft/Top/Right/Bottom` は `macBinding.mirrorCanvas.window` が紐付いている場合のみ `MirrorCanvas.crop` へ変換する」としているが、`macBinding.mirrorCanvas` は実装されていない。本設計は、周回設定に紐付けたベースYAMLのトップレベル `mirror_canvas.window` を「紐付いたキャリブレーション」として扱う。`FgaMacBinding` に新しいフィールドは足さない。
2. 同3.5節は Rust 未対応の Fine-Tune 項目を「設定保存のみ」の注記付きで編集可能としていたが、本設計は互換保存のみ・OS置換の項目を編集不可（値は保持）にする。Issue の「保存のみの値を『有効』と表示しない」「適用不可能な値は無効化」に合わせた変更。
3. Fine-Tune の待機の既定値を FGA の値からエンジンの既定値に変え、類似度とスキル後待機に「未設定（エンジン既定）」を導入する。旧 prefs.json は実効値を保つよう移行する（4.4節）。

## 7. 実機未検証として残す項目

- 実機のiPhoneミラーリングでのカスタム余白（実ウインドウの余白とゲーム内ボタン配置）での認識と入力。
- 実機での待機・類似度の変更が周回の成功率・速度に与える影響。
- 実機周回での画面録画ファイルの内容、デバッグ枠がミラーリングウインドウに正しく重なること（モニターのGUI描画は自動テスト対象外）。
- 設定画面の SwiftUI 表示そのもの（区分ラベル・無効化・赤字の拒否理由）。ロジックは Swift ハーネスで、表示は目視確認が必要。
