# Issue #30 サポート画像の登録・照合・再利用 実装計画

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** サポート画像の登録を Rust の照合規則（`support-crops --register`）に一本化し、保存時の正規化・曖昧拒否・重複防止・サーバーと登録形式の版の記録・適用先の案内を行う。戦闘中の顔が交代・変身・ターン変更後に古いまま使われないことをテストで固定する。

**Architecture:** Rust の `src/native_vision/support.rs` に `register_crop` と付帯情報の検査を置き、`support-crops` に `--register` を追加する。Swift は SwiftUI に依存しない `SupportImageLibrary.swift` から CLI を呼び、`SupportImages.swift` は表示だけにする。

**Tech Stack:** Rust 1.95.0（png 0.18 の tEXt チャンク、unicode-normalization、sha2、tempfile、clap 4）、Swift 5 モード（Foundation・ImageIO・CryptoKit・Combine）。

**Spec:** `docs/superpowers/specs/2026-12-19-issue-30-support-images-design.md`

## Global Constraints

- cargo を使うコマンドは `export PATH="/opt/homebrew/opt/rustup/bin:$PATH" &&` を先頭に付ける。`cargo test` は `caffeinate -d -u cargo test ...` で実行する。
- `cargo fmt`（全体整形）は実行しない。変更した行だけ rustfmt 準拠にする（`cargo fmt --check 2>&1 | grep '^Diff in'` が base の20 hunk 以外を含まない）。
- `src/native_vision/live.rs`・`mod.rs`・`pixels.rs`、`scripts/monitor/FgaModels.swift`・`FgaStore.swift`・`FgaBattleConfigListView.swift` は変更しない。`src/catalog.rs` は `Registration::load` の呼び出しに `q.server` を加える1か所だけ。
- 個人画像・元の checkout の `.local` を使わない。テスト画像は一時ディレクトリで合成するか、worktree の `.local/upstream/mash` の公開画像を使う。
- 登録形式の版は `1`。tEXt のキーは `fgo-support-server`・`fgo-support-kind`・`fgo-support-format`。種類の値は `portrait`・`player`・`normal_ce`・`grand_ce1`・`grand_ce2`・`grand_ce3`（`support.images` のキーと同じ）。ファイル名の接頭辞は従来どおり `portrait-`・`player-`・`ce-`・`grand-1-`・`grand-2-`・`grand-3-`。
- 保存先は従来どおり JP は `.local/support-library/<登録名>/`、それ以外は `.local/servers/<code>/support-library/<登録名>/`。ファイル0600、ディレクトリ0700、シンボリックリンクを辿らない。
- 新しいテストは、本番コードに一時的な変異を入れて失敗することを確かめ、変異は戻す。
- commit メッセージ末尾に `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` と `Claude-Session: https://claude.ai/code/session_018Uj54DrBfWDXTY6icNHizz` の2行。対象ファイルだけを `git add <path>` する。

## Review Focus

- 登録名が `-` で始まる：CLI の引数として解釈されず登録名として保存される（Swift は `--group=<名前>` で渡す）。Task 2 のテストで固定。
- 同じプレビューから2件続けて保存：2件目は保存直前のライブラリで照合し、1件目と同じ画像なら同じ名前では「登録済み」、別名では拒否。Task 1 のテストで固定。
- 付帯情報のない既存の登録画像：従来どおり読み、周回中の照合結果が変わらない。Task 1 のテストで固定。
- 空白に近い候補（空の冠位礼装枠）：保存を拒否し、ファイルもディレクトリも作らない。Task 1 のテストで固定。
- Rust の失敗文にパスが含まれる場合：Swift は固定文言だけを表示し、パスや未知の診断を出さない。Task 3 のテストで固定。

---

### Task 1: Rust の登録関数と付帯情報の検査

**Files:**
- Modify: `src/native_vision/support.rs`
- Modify: `src/native_vision/support/import.rs`
- Modify: `src/catalog.rs`（`Registration::load` の呼び出しに `q.server`）
- Test: `src/native_vision/support.rs` の `mod tests`

**Interfaces:**
- Produces:
  - `pub const REGISTRATION_FORMAT: u32 = 1;`
  - `pub struct CropRegistration<'a> { pub kind: CropKind, pub group: &'a str, pub server: GameServer, pub png: &'a [u8] }`
  - `#[derive(Serialize)] #[serde(rename_all = "snake_case")] pub enum RegisterStatus { Saved, AlreadyRegistered }`
  - `#[derive(Serialize)] pub struct Registered { pub status: RegisterStatus, pub kind: CropKind, pub group: String, pub server: GameServer, pub format: u32, pub directory: PathBuf, #[serde(skip_serializing_if = "Option::is_none")] pub file: Option<PathBuf> }`
  - `pub fn register_crop(request: CropRegistration<'_>, root: &Path) -> Result<Registered>`（`root` は `.local` に当たる。`server.registration(root).join("support-library")` へ保存）
  - `fn read_library(root: &Path, server: GameServer) -> Result<(Library, [u8; 32])>`
  - `Registration::load(root, server, groups, servants, friend_names, hash)`（第2引数に `GameServer`）
  - `pub fn match_library(source, anchor, library_root, server, include_crops, canvas, similarity)`（`library_root` の次に `GameServer`）
  - `CropKind::prefix(self) -> &'static str`（`from_filename` の逆）
  - `import.rs`：`pub(super) fn registration_name(group: &str) -> Result<String>`、`pub(super) fn ensure_directory(path: &Path) -> Result<()>`、`pub(super) fn group_directory(library: &Path, group: &str) -> Result<PathBuf>`（NFCで同じ名前の既存ディレクトリを返し、複数あれば失敗、なければ `library.join(group)`）。`import_fga` もこれらを使う（文言は変えない）。

- [ ] **Step 1: 失敗するテストを書く**（`src/native_vision/support.rs` の `mod tests`。合成画像は既存の `image()` と LCG パターンで作る）
  - `registered_crops_normalize_names_and_scales_and_reject_other_names`：85×68 の顔 P を `"ガラテア"`（NFD: `"カ\u{3099}ラテア"`）で登録 → `Saved`、ディレクトリ名は NFC、ファイル名は `portrait-` で始まり、tEXt に `fgo-support-server=jp`・`fgo-support-kind=portrait`・`fgo-support-format=1`。P を最近傍で2倍にした 170×136 を NFC の `"ガラテア"` で登録 → `AlreadyRegistered`、ファイル数1のまま。P を `"別名"` で登録 → エラーに「別の登録名「ガラテア」と一致」、`別名` ディレクトリなし。別の画像 Q を `"ガラテア"` で登録 → `Saved`（ファイル2）。Q の2倍を新しい名前で登録したライブラリは等倍の Q と照合される（`preview` 相当：`read_library` + `match_crop` で `Matched { group }`）。不正な登録名（`""`・`" 前"`・`".x"`・`"a/b"`・`"a:b"`・`"a\\b"`・`"a\u{0}"`）・寸法違い（86×68）・単色の画像はエラーで、ライブラリにファイルを作らない。
  - `ambiguous_libraries_reject_new_names_and_stay_unmatched_at_run_time`：同じ画像を2つの登録名ディレクトリへ手で置く → 3つ目の名前で登録するとエラー「複数の登録名と一致」、同じ画像の `match_crop` は `Ambiguous`、`Registration::load(..., servants: [一方])` の `read` は `servant == Some(false)`。
  - `registration_metadata_rejects_other_servers_versions_and_kinds`：CN で登録 → `servers/cn/support-library/...`、JP のライブラリは作られない。そのファイルを JP のライブラリへコピー → `read_library(jp)` がエラー「サーバーが保存先と異なります」。版を `2` にした PNG → エラー「版 2 は未対応」。`fgo-support-kind=player` の画像を `portrait-x.png` に置く → エラー「種類がファイル名と異なります」。3キーのうち1つだけ → エラー「付帯情報が不完全」。付帯情報なしの画像は従来どおり読める。
- [ ] **Step 2: テストが失敗することを確認**
  Run: `cargo test --locked --lib native_vision::support` → 未定義の `register_crop` でコンパイル失敗
- [ ] **Step 3: 実装**
  - 画像は `super::pixels::decode` で読み（`normalize_to_color8` 後の色形式）、`Pixels::from_decoded` で照合用の灰色画像を作る。2倍は `half_size`。保存する PNG は同じ色形式・8bit で再エンコードし、tEXt の3キーを `write_header` 前に加える。ファイル名のハッシュは幅・高さ・画素列の SHA-256。
  - 照合は `match_crop(&frame_1x, Rect(0, 0, w, h), library.get(&kind), MIN_SIMILARITY)`。ロックは `File::open(&library)?.lock()`、書き込みは `tempfile::NamedTempFile::new_in(group_dir)` → `sync_all` → `persist_noclobber`。既存ファイルと衝突したら `AlreadyRegistered`。
  - 付帯情報は `png::Decoder::new(Cursor::new(&bytes)).read_info()?.info().uncompressed_latin1_text` から読む。`import_fga` の PNG にも同じ3キーを付ける。
- [ ] **Step 4: テストが通ることを確認**
  Run: `caffeinate -d -u cargo test --locked --lib native_vision::support` と `caffeinate -d -u cargo test --locked --test support_import --test native_vision --test preferred_support --test support` → すべて PASS
- [ ] **Step 5: 変異の確認**：`match_crop` の別名一致の拒否を外す、付帯情報のサーバー比較を外す、の2つでそれぞれテストが失敗することを確かめて戻す。
- [ ] **Step 6: Commit** `feat(support): register crops with the run-time matching rule and tag server and format`

### Task 2: `support-crops --register` の CLI

**Files:**
- Modify: `src/bin/support-crops.rs`
- Create: `tests/support_register.rs`

**Interfaces:**
- Consumes: Task 1 の `register_crop`・`CropRegistration`・`Registered`。
- Produces: `support-crops --register <kind> --group=<name> --server <jp|cn|tw|en|kr>`。標準入力のPNG（8 MiBまで）を登録し、成功時は終了0で `Registered` のJSONを1行出力（`directory`・`file` は `.local/...` の相対パス）。拒否・失敗は終了1で標準エラーに `Error: <文言>`。`--group` は `--import-fga` か `--register` と併用（それ以外はエラー）。`--register` は位置引数の画像・`--live`・`--profile-library`・`--quest`・`--tab-yaml`・`--anchor`・`--library`・`--include-crops`・`--import-fga` と併用不可。

- [ ] **Step 1: 失敗するテストを書く**（一時ディレクトリを cwd にして実行）
  - `register_cli_saves_tagged_crops_per_server_without_following_links`：`--register portrait --group=-先頭ハイフン --server jp` が終了0、JSON の `status == "saved"`・`group`・`server == "jp"`・`format == 1`・`file` が `.local/support-library/-先頭ハイフン/portrait-` で始まる。同じ入力で `already_registered`。`--server en` で `.local/servers/en/support-library/` に保存。ファイルの権限0600、ディレクトリ0700。登録名ディレクトリが外部へのシンボリックリンクなら失敗（「実ディレクトリ」）し、リンク先は空のまま。`--register` と位置引数の画像の併用、`--group` 単独はエラー。
  - `registered_images_stay_in_ignored_local_storage`：上の保存先がすべて `.local/` で始まり、`CARGO_MANIFEST_DIR/.gitignore` の行に `.local/` がある。
- [ ] **Step 2: 失敗を確認** Run: `caffeinate -d -u cargo test --locked --test support_register` → 未知の引数でFAIL
- [ ] **Step 3: 実装**（`clap` の `value_parser` で種類を serde と同じ名前で受ける。`image` は `required_unless_present_any = ["live", "register"]`）
- [ ] **Step 4: 通過を確認** Run: `caffeinate -d -u cargo test --locked --test support_register --test support_import --test native_vision` と `caffeinate -d -u cargo test --locked --test cli live_support_crops` → PASS
- [ ] **Step 5: Commit** `feat(support): add support-crops --register for GUI registration`

### Task 3: Swift の登録画面を Rust の登録に切り替える

**Files:**
- Create: `scripts/monitor/SupportImageLibrary.swift`
- Modify: `scripts/monitor/SupportImages.swift`、`tests/data/SupportImagesTest.swift`、`scripts/monitor/install.sh`（ファイル一覧に1件）、`tests/monitor_offline.sh`（compile 行と引数）、`tests/monitor_hosting.sh`（cat 一覧に1件）、`tests/clean_checkout.sh` は変更不要（`scripts/monitor/*.swift` を含む）
- Modify: `README.md`（サポート画像の登録の節）、`docs/epic2/results.md`（Swift 確認コマンドのファイル）、`docs/epic2/decisions.tsv`（1行追記）

**Interfaces:**
- Consumes: Task 2 の CLI。
- Produces（`SupportImageLibrary.swift`、SwiftUI を import しない）:
  - `enum SupportImageLibrary`。`struct Crop`（保存プロパティは既存と同じ `server, id, kind, label, registration, image, normalizedPNG`。計算プロパティ `field: String?`：`portrait→portrait`、`player→player`、`ce→normal_ce`、`grand-1→grand_ce1` など）、`enum Source`、`final class Request`、`nonisolated static func read(root:file:profile:) throws -> [Crop]`。
  - `struct Registration: Decodable { enum Status: String, Decodable { case saved, alreadyRegistered = "already_registered" }; let status; let kind: String; let group: String; let server: String; let format: Int; let directory: String; let file: String? }`
  - `nonisolated static func register(root: URL, crop: Crop, group: String) throws -> Registration`（`target/debug/support-crops --register <field> --group=<trimmed> --server <crop.server>`、PNG は `normalizedPNG` か `image` を ImageIO で PNG 化したもの）
  - `struct SaveResult { let stored: Bool; let message: String }` と `static func save(root:crop:group:) async -> SaveResult`
  - `enum RegistrationFailure: String, LocalizedError` と `static func from(_ tail: Data) -> Self`（「別の登録名」→ 名前を添えた固定文言、「複数の登録名」「登録名が不正」「寸法」「特徴」「実ディレクトリ」「サーバーが保存先と異なります」「版」「種類がファイル名」「付帯情報」「別の画像登録が進行中」、起動失敗、その他）
  - `static func destinations(field: String) -> [String]`、`static func guidance(for: Registration) -> String`、`static let readOnlyNotice: String`
  - `@MainActor final class SupportImageSession: ObservableObject`（既存のまま移動）
- `SupportImages.swift`：`typealias Crop = SupportImageLibrary.Crop`（`Request`・`Source` も）。保存ボタンは `SupportImageLibrary.save` を呼び、`stored` なら保存済みにする。登録画面に `readOnlyNotice` を表示。

- [ ] **Step 1: テストを書き換える**（`SupportImagesTest.swift`。`--mock-only <support-crops>` で実バイナリを受け取り、模擬の読み取りスクリプトは `--register` のときだけ実バイナリへ `exec` する）
  - 既存の検査（サーバー別の保存先、未知サーバーの拒否、別PNGの座標の拒否、ライブの引数、中止した読み取りの破棄、失敗文言にパスを出さない、ライブラリを勝手に作らない）を維持する。模擬の候補画像は 85×68 の模様にする。
  - 追加：同じライブ候補の再保存で `alreadyRegistered`・ファイル1件。別の登録名での保存は失敗し、文言に「別の登録名」と元の登録名を含みパスを含まない。保存先のシンボリックリンク・`.hidden`・`../other`・NUL を含む名前は失敗しリンク先は空。ファイルの権限0600。`guidance` が種類ごとに表の設定名とサーバーを含む。`readOnlyNotice` が「クリック」「出撃」を含む。`RegistrationFailure.from` が未知の診断・パスを表示しない。
  - `--mock-bridge`（`offline_mcp.py crops-ui`）は保存した PNG のバイト一致の代わりに、画素寸法が `normalizedPNG` と同じで `register` が `saved` を返すことを確かめる。
- [ ] **Step 2: 失敗を確認**：`/usr/bin/swiftc -swift-version 5 -warnings-as-errors scripts/monitor/SupportImageLibrary.swift tests/data/SupportImagesTest.swift` がファイル未作成で失敗
- [ ] **Step 3: 実装**（既存コードの移動と、上の Produces の追加）。`install.sh`・`monitor_offline.sh`・`monitor_hosting.sh` のファイル一覧を更新。
- [ ] **Step 4: 通過を確認**
  - `cargo build --locked --bins` のあと、`swiftc ... SupportImageLibrary.swift SupportImagesTest.swift` を実行し `--mock-only "$PWD/target/debug/support-crops"` → 2行の成功メッセージ
  - 公開画像で完全モード：`<bin> "$PWD/target/debug/support-crops" "$PWD/.local/upstream" "$PWD/.local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/support/jp_select.png"` → 成功
  - `.venv/bin/python tests/data/offline_mcp.py target/debug/fgo crops-ui <bin>` → 終了0
  - シム経由の全体コンパイル `typecheck_monitor.sh <worktree>` → compile passed
- [ ] **Step 5: 変異の確認**：`register` の `--group=` を `--group` と別引数にする、`RegistrationFailure.from` で診断をそのまま返す、の2つで失敗することを確かめて戻す。
- [ ] **Step 6: 文書**：README の登録の節に「保存時の照合（登録済み・別名・複数名）、付帯情報（サーバー・登録形式の版1）、読み取りは操作しない、保存後の案内、`--register` の使い方」を追記。`docs/epic2/results.md` の Swift 確認コマンドを `SupportImageLibrary.swift` に替える。decisions.tsv に1行。
- [ ] **Step 7: Commit** `feat(monitor): save support crops through the Rust registration and show where to use them`

### Task 4: 戦闘中の詳細の顔が古いまま使われないことを固定する

**Files:**
- Test: `src/native_vision/details.rs`（新しい `#[cfg(test)] mod tracking_tests`）

**Interfaces:**
- Consumes: 既存の `Reader::open(root, &ServantDetails)`・`Reader::observe(&mut self, &Pixels, &mut Observation, Similarity, bool)`。

- [ ] **Step 1: テストを書く** `detail_faces_are_dropped_after_order_change_transform_and_turn_change`：697×392 の合成画面と `details-{open-1..3,identity-1..3,tab,info,close}.png` を一時ディレクトリに作る。ターン1で前衛1・2の顔A・Bを取得 → `order_change` 画面を観測 → 同じターンの戦闘画面で `detail_slot == Some(1)`（3ではない）。3人分（C・B・D）を取り直すと返る顔の1人目は C に一致し A に一致しない。ターン2の戦闘画面で `None`・`detail_slot == Some(1)`。2人分取得後、詳細ボタンが見えない戦闘画面（演出・変身）を挟むと `Some(1)` に戻る。ウインドウ番号が変わった戦闘画面でも `Some(1)`。識別の印が2つ写った詳細画面はエラー。
- [ ] **Step 2: 実行** Run: `caffeinate -d -u cargo test --locked --lib native_vision::details` → PASS（本番コードは変えない）
- [ ] **Step 3: 変異の確認**：交代画面でのリセット、詳細ボタンが見えないときのリセット、キー変更時のリセットをそれぞれ外すとテストが失敗することを確かめて戻す。
- [ ] **Step 4: Commit** `test(details): keep detail faces from outliving order changes, transforms and turns`
