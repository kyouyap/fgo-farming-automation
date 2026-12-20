# Issue #30 サポート画像と戦闘用の手本の登録・照合・再利用 設計

- 状態: 自律判断（人間未レビュー）
- 日付: 2026-12-19
- 対象: [#30](https://github.com/kyouyap/fgo-farming-automation/issues/30)（Epic #20 の子Issue。既存台帳 `docs/epic2/features.tsv` の8・9行。旧Issue #6・#17）
- base: `cb9c5d197f1418ecfd945581a8b3c76ac185ae8d`
- 経路: 重量経路（architectural + high-risk）。個人の端末画像の保存範囲と、周回中に使う照合（`src/native_vision/support`）の判定を扱うため

## 目的

サポート画像の登録を、周回中と同じ照合規則で一本化する。登録の時点で次が分かり、誤った登録を残さないようにする。

1. ライブ画面または保存PNGから読んだ顔・プレイヤー名・通常礼装・冠位礼装3枠の候補について、登録済み（同じ登録名で一致）・別の登録名と一致・複数の登録名と一致を区別する。
2. 保存するときに、登録名と画像を周回中と同じ規則で正規化し、別の登録名や複数の登録名と一致する画像を保存しない（曖昧拒否）。同じ登録名で一致済みの画像は重複して保存しない。
3. 保存したPNGに、サーバーと登録形式の版を記録する。読み込み時に、保存先のサーバー・種類・版と食い違う画像を使わない。
4. 保存後に、その登録名をどの設定欄で使えるか（適用先）を表示する。
5. 読み取り操作は、クリック・出撃・自動保存をしないことを画面に表示する。

あわせて、戦闘中に取得する前衛の顔（詳細画面から取得する顔）が、交代・変身・ターン変更の後に古い顔のまま使われないことをテストで固定する（features.tsv 9行「交代後に古い顔を使わない」の `tests` が空欄）。

## 対象外

- 実機（iPhoneミラーリング）での読み取り・入力、`--ignored` 付きの実機テスト、OS権限の変更。
- 登録済み画像の削除・名前変更・一覧画面（ui-parity 設計の「サポート画像管理」の閲覧・削除・整理）。今回は登録の入口だけを扱う。削除は利用者がFinderで行う現状のまま。
- 周回設定GUI（`FgaBattleConfigDetailView.swift`）での登録名の選択肢表示。並行中の #27 が `FgaModels.swift`・`FgaBattleConfigListView.swift` を触るため、今回は案内文で設定欄を示すだけにする。
- `TemplateEditor.swift`（任意の保存先へのテンプレート切り出し）。登録台帳を持たず、照合は各手本ファイル単位のため、本Issueの受入条件に直結する欠落がない。
- 戦闘中の顔照合（`src/native_vision/faces.rs`・`details.rs`）の判定ロジックの変更。テストで欠陥が見つかった場合だけ直す。
- `src/native_vision/live.rs`・`mod.rs`・`pixels.rs`（未 merge の PR #48 が触る）の変更。

## 現状

- `scripts/monitor/SupportImages.swift` が `support-crops --profile-library`（保存PNG）または `--live`（ミラーリング2回読み）を呼び、行ごとの6候補と照合状態（`matched`・`unmatched`・`ambiguous`）を受け取って表示する。保存はSwiftが `.local/support-library/<登録名>/`（JP以外は `.local/servers/<code>/support-library/`）へ `O_NOFOLLOW` で直接書く。
- 保存時に照合を確かめないため、すでに別の登録名と一致している画像を新しい登録名で保存でき、その後の照合はどちらも `ambiguous` になる（既存の `SupportImagesTest.swift` はこの手順で曖昧表示を確かめている）。周回中は曖昧な候補を選ばない（`Registration::read`）が、利用者は登録した画像が使えない理由を後から知る。
- 同じ登録名に同じ画像を何度でも保存できる。空白に近い候補（空の冠位礼装枠など）も保存でき、読み込み時に特徴なしとして黙って捨てられる。
- 登録名のUnicode正規化（NFC）は Rust の読み込み側（`read_library`）と FGA 取込（`import_fga`）だけが行い、Swift の保存は入力のまま書く。
- 保存先のサーバーはディレクトリでしか分からず、画像を別のサーバーのフォルダへ移すと、そのサーバーの手本として読まれる。登録形式（切り出し位置・寸法）の版の記録はない。
- 保存後は保存先のパスを表示するだけで、どの設定欄で使うかの案内はない。読み取りボタンには、操作しないことの表示がない（CLIのヘルプには「操作・保存なし」とある）。
- `SupportImages.swift` は `@State` を含むため、この環境（Command Line Tools のみ）では `SupportImagesTest.swift` をコンパイルできない（base で確認）。

## 比較案

### 案A：登録をRustの `support-crops --register` に一本化する（採用）

- Rust に `support::register_crop` を追加する。入力は候補のPNG（等倍または2倍）、種類、登録名、サーバー。
  - 登録名：NFCへ正規化し、`import_fga` と同じ規則（空・前後の空白・先頭の`.`・`/`・`\`・`:`・制御文字を拒否）で検査する。規則は1つの関数にまとめ、両方から使う。
  - 画像：種類ごとの寸法の等倍または2倍だけを受け付ける。照合用に端の2pxを除いた画像に特徴がなければ拒否する。
  - 照合：保存先ライブラリを周回中と同じ `read_library`・`match_crop`（基準の類似度0.98）で読み、候補自身と照合する。一致なしなら保存。同じ登録名だけに一致なら保存せず「登録済み」を返す。別の登録名に一致、または複数の登録名に一致なら拒否する。
  - 書き込み：ライブラリのディレクトリをロックし（`import_fga` と同じ）、各階層が実ディレクトリであることを確かめ（シンボリックリンクを拒否）、`<種類>-<画素のSHA-256>.png` へ上書きせずに書く。ファイルの権限は0600、ディレクトリは0700。
  - 付帯情報：PNGの tEXt チャンクに `fgo-support-server`・`fgo-support-kind`・`fgo-support-format` を書く。画素と色の形式は受け取ったまま保つ。
- `read_library` は付帯情報があれば、サーバー・種類（ファイル名の接頭辞）・版を確かめ、食い違えばパスを示して失敗する（寸法違いと同じ fail-closed）。付帯情報のない既存の画像は従来どおり読む。`import_fga` の保存にも同じ付帯情報を付ける。
- CLI：`support-crops --register <種類> --group=<登録名> --server <サーバー>` が標準入力のPNGを登録し、結果をJSONで返す。
- Swift：判定・正規化・曖昧判定は持たない。読み取り・デコード・登録呼び出し・失敗文言・適用先の案内を SwiftUI に依存しない新しいファイル `SupportImageLibrary.swift` へ移す。`SupportImages.swift` は表示だけを残す。
- 利点：登録と周回中の照合が同じ関数・同じ閾値になる。保存直前にロックの中で最新のライブラリと照合するので、同じプレビューから続けて保存しても曖昧な登録が残らない。FGA取込と同じ保護をGUI登録にも適用できる。テストを Rust と非SwiftUIの Swift で書ける。
- 欠点：Swift の保存処理（`openat` で固定した書き込み）を Rust へ移すため、既存の保存先保護のテストを Rust 側にも用意する必要がある。`install.sh`・`tests/monitor_offline.sh`・`tests/monitor_hosting.sh` のファイル一覧に1ファイル追加する（未 merge の PR #49 が同じファイルを触る）。

### 案B：Swiftの保存を残し、プレビューの照合状態で保存を止める

- 利点：変更がSwiftに閉じる。
- 欠点：プレビューは保存より前の照合で、同じプレビューから2件目を保存するときには古い。周回中の照合規則と別の判定をSwiftに持つことになり、委譲値の「判定はRust・非SwiftUI型に置く」に反する。Unicode正規化も二重に持つ。

### 案C：Rustに照合だけを問い合わせ、書き込みはSwiftで行う

- 利点：Swiftの書き込み保護をそのまま使える。
- 欠点：照合と書き込みが別プロセスになり、その間に別の登録が入ると曖昧な登録が残る（ロックを共有できない）。手順が2回になり、失敗時の扱いが複雑になる。

案Aを採る。案Bは保存時の照合が古く、判定を二重に持つため、案Cは照合と書き込みの間の競合を防げないため採らない。

### 「版」の扱い

Issueの「サーバーと版を付けて保存」の版は、登録形式の版（候補の切り出し位置・寸法・正規化の版）と解釈する。Mac版には FGA のような同梱画像パックがなく（`docs/epic2/settings-coverage.tsv` の `supportImagesExtractedVersion` は「固定した依存で管理する」）、照合結果を左右するのは登録時の切り出し形式だけだからである。現在の形式を `1` とし、切り出し位置や寸法を変えるときに上げる。付帯情報のない既存の画像は版1として扱う。

## 設計

### Rust（`src/native_vision/support.rs`・`support/import.rs`・`src/bin/support-crops.rs`）

- `pub const REGISTRATION_FORMAT: u32 = 1`。
- `pub struct CropRegistration<'a> { kind, group, server, png }` と `pub fn register_crop(request, root) -> Result<Registered>`。`Registered` は `status`（`saved` | `already_registered`）、`kind`、`group`（NFC）、`server`、`format`、`directory`、`file`（保存したときだけ）をJSONにする。
- 拒否の文言：「この画像は別の登録名「<名前>」と一致するため保存できません」「この画像は複数の登録名と一致するため保存できません」「登録名が不正です」「登録画像の寸法が異なります」「登録画像に十分な画像の特徴がありません」「登録先は実ディレクトリが必要です」。
- `read_library(root, server)`：付帯情報の検査を加える。「登録画像のサーバーが保存先と異なります」「登録画像の種類がファイル名と異なります」「登録画像の版 <n> は未対応です」「登録画像の付帯情報が不完全です」。呼び出し元（`match_library`・`preview_templates`・`Registration::load`・`import_fga`）へサーバーを渡す。`Registration::load` の呼び出し（`src/catalog.rs`）に `q.server` を1引数加える。
- CLI：`--register` は位置引数の画像・`--live`・`--profile-library`・`--quest`・`--tab-yaml`・`--anchor`・`--library`・`--include-crops`・`--import-fga` と併用しない。`--group` は `--import-fga` か `--register` と併用する。種類の値は `support.images` のキーと同じ（`portrait`・`player`・`normal_ce`・`grand_ce1`〜`grand_ce3`）。標準入力は8 MiBまで。

### Swift（`scripts/monitor/SupportImageLibrary.swift` 新規・`SupportImages.swift`）

- `enum SupportImageLibrary`：`Crop`・`Source`・`Request`・`read`・`decode`（既存の移動）、`register(root:crop:group:)`（`support-crops --register` を呼ぶ）、`save(root:crop:group:) async`（画面用の結果文）、`RegistrationFailure`（標準エラーの断片から固定文言を選ぶ。パスや未知の診断を表示しない）、`destinations(field:)`・`guidance(for:)`（適用先の案内）、`readOnlyNotice`。
- `Crop` の保存プロパティは変えない（`MonitorHostingTest.swift` の初期化を保つ）。`Crop.field`（`support.images` のキー）は `kind` から計算する。
- `SupportImageSession` も同じファイルへ移す（Combine の `ObservableObject`。SwiftUI に依存しない）。
- `SupportImages.swift`：`typealias Crop`・`Request`・`Source` を残し、保存ボタンは `SupportImageLibrary.save` を呼んで結果文を表示するだけにする。読み取りボタンの近くに `readOnlyNotice` を表示する。

適用先の案内（保存・登録済みのどちらでも表示）：

| 種類 | 案内する設定 |
|---|---|
| 顔 `portrait` | 周回設定の「希望サーヴァント」、YAMLの `support.images.portrait` |
| 名前 `player` | 周回設定の「フレンド名」（フレンドのみ）、YAMLの `support.images.player` |
| 通常礼装 `normal_ce` | YAMLの `support.images.normal_ce`（冠位礼装の枠とは併用不可） |
| 冠位礼装 `grand_ce1`〜`3` | YAMLの `support.images.grand_ce1`〜`grand_ce3` |

案内には登録したサーバーを添え、そのサーバーの周回設定でだけ使えることを示す。

### 戦闘中の顔（`src/native_vision/details.rs` のテストだけ）

詳細画面の顔の取得は、(Wave, ターン, ウインドウ配置) が変わる、前衛の詳細ボタンが見えなくなる（スキル演出・変身・メニュー）、詳細と戦闘以外の画面（交代画面など）を観測する、のいずれかで捨てる。合成した手本と画面でこれを固定する単体テストを加える。本番コードは変えない（テストで欠陥が見つかった場合だけ直す）。

## 受入条件と実装・テストの対応

| 受入条件 | 実装・テスト |
|---|---|
| 同名の異なる画像を正規化する | `register_crop`：同じ登録名に別の画像（再臨・霊衣差分）を追加でき、両方が同じ登録名に一致する。NFDの登録名はNFCのディレクトリへ保存され、NFCで再登録すると「登録済み」。Rust単体テスト `registered_crops_normalize_names_and_scales_and_reject_other_names` |
| 複数登録名で曖昧を拒否する | 同じ画像を別の登録名で保存すると拒否。手作業で2つの登録名に同じ画像を置いた状態では、3つ目の登録名での保存を拒否し、照合は `ambiguous`。同上と `ambiguous_libraries_reject_new_names_and_stay_unmatched_at_run_time`、既存 `preferred_crops_read_each_row_and_reject_shared_image_groups`。Swift `SupportImagesTest`（ライブ候補を2つ目の登録名で保存すると拒否文言） |
| 異なる倍率で正規化する | 2倍の候補は等倍の手本と同じ登録名に一致し「登録済み」。2倍で登録した画像は等倍の画面に一致。既存 `support_library_matches_variants_and_rejects_conflicting_groups`（1.5倍の画面） |
| 異なる版・サーバーで曖昧を拒否する | 付帯情報のサーバーが保存先と異なる画像、未対応の版、種類の食い違いを `read_library` が拒否。付帯情報のない既存画像は読む。CNで登録した画像はJPのライブラリに入らない。`registration_metadata_rejects_other_servers_versions_and_kinds`、CLI `register_cli_saves_tagged_crops_per_server_without_following_links`、Swift `verifyCustomServers` |
| 自分・フレンドの顔を古い手本と混同しない | 戦闘中のカードの所属は、サポート印が顔と同じ画面で確認できたときだけ借りた前衛とする（既存 `borrowed_cards_require_both_labels_in_the_same_view`、`ambiguous_and_unverified_portraits_do_not_assign_a_slot`）。サポート一覧の名前の手本は登録名ごとに分かれ、別名一致を拒否（上記） |
| 交代・変身後の顔を古い手本と混同しない | 追加 `detail_faces_are_dropped_after_order_change_transform_and_turn_change`（details.rs）。既存 `registered_reserve_priority_follows_actor_across_front_positions`（登録した控えの顔が位置の入れ替えに追従） |
| キャンセルで保存なし | 既存 Swift `verifyLivePreview`（中止した読み取りの結果を表示しない、保存は押したときだけ、失敗時にライブラリを作らない）を新しいファイル構成で実行。登録は保存ボタンからだけ呼ばれる |
| 個人画像をGitに含めない | 登録先が `.local/` 配下で、`.gitignore` が `.local/` を除外することを CLI テスト `registered_images_stay_in_ignored_local_storage` で確認。テストの画像は一時ディレクトリで合成し、元の checkout の `.local` を読まない |
| 適用先まで案内する | `SupportImageLibrary.guidance`・`destinations`（Swift 非SwiftUIテスト） |
| クリックや出撃をしない読み取り操作を区別する | `readOnlyNotice` を登録画面に表示。ライブ読み取りが `status`・`screenshot` 以外のMCP要求を送らないことは既存 `live_support_crops_are_read_only_and_reject_changes`・`offline_mcp.py crops-ui` |

## 関連する既存判断

- `docs/epic2/decisions.tsv` 2026-12-15T22:34:38+09:00 #6 #17「選択した画像だけを別保存／実行中の設定と個人画像を保護」：維持する。保存は利用者が押した候補だけで、保存先は従来と同じ。
- 同 2026-12-15T13:57:48Z #6「登録名をプレビューに表示／複数名への一致で自動選択しない」：維持し、保存時にも複数名・別名への一致を拒否する方向へ強める。既存の Swift テストが行っていた「別名で重複保存して曖昧表示を確かめる」手順は、「別名の保存を拒否し、手作業で置いた重複は曖昧表示」に置き換える。
- 同 2026-12-15T15:16:00Z #6 #7「画像グループを同じ行で照合」：変えない。
- `docs/superpowers/specs/2026-12-18-fga-ui-parity-design.md`：`support-crops` の既存オプションと `.local/support-library`・`servers/<code>/support-library` の配置を変えない（追加だけ）。既存の登録画像（付帯情報なし）はそのまま読む。
- 判断変更：なし。新しい判断として「サポート画像の登録をRustの照合規則で一本化し、サーバーと登録形式の版をPNGに記録する」を decisions.tsv に追記する。

## 実装中に加えた判断（2026-12-20）

- `--server` を `--library` でも使えるようにした（`--quest` とは併用不可。優先順は `--server`、周回YAMLのサーバー、JP）。`--quest` なしの `--library` は JP 扱いのため、付帯情報付きの非JPライブラリを照合できなくなるため。テスト `library_check_follows_the_server_option`。
- 付帯情報が食い違う登録画像は、保存だけでなく読み取り（保存PNG・ライブ）でも `read_library` が止める。GUIは読み取りの失敗でも原因（別サーバー・未対応の版・種類違い・付帯情報の不足・寸法違い）を固定文言で表示し、パスや未知の診断は表示しない（`RegistrationFailure.library`）。
- GUIから送るPNGはRGBAのため、RGBAの画素と色形式を保ったまま付帯情報を付けて保存することをCLIテストで確認した。
- 戦闘中の詳細の顔は、テストで欠陥が見つからず、本番コードを変えていない。

## 実機未検証として残す項目

- 実機のミラーリング画面から読んだ候補を新しい登録経路で保存し、周回のサポート選択で一致すること。
- 実機の詳細画面での顔の取得と、交代（オーダーチェンジ）・変身の直後に古い顔を使わないこと（保存画像の `--ignored` テストは非公開画像が必要で未実行）。
- SwiftUIの画面（`SupportImages.swift`）の表示。この環境では `@State` を含むファイルを型検査用の置換（シム）経由でしかコンパイルできず、`tests/monitor_hosting.sh` の寸法検査は実行できない。
