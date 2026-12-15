# 依存関係と素材の監査

[#18](https://github.com/kyouyap/fgo-farming-automation/issues/18) の配布物に関する調査記録。対象は Apple Silicon Mac の Rust CLI、Swift モニター、固定版 mirroir-mcp、および読み込む認識資源。著作権表示は [第三者通知](../../THIRD_PARTY_NOTICES.md) を参照する。

## 確認した出典

| 対象 | 用途と確認結果 |
| --- | --- |
| Mash | `build.rs` が固定版から Rust の定数と関数を抜き出してコンパイルする。Mash 独自コードの MIT 全文を第三者通知に保持した。日本版・共通のテンプレートや保存画像の利用には、同じ固定版の第三者通知にあるゲーム素材の記載を参照する。 [LICENSE][mash-license] · [THIRD_PARTY_NOTICES][mash-notices] |
| FGA | Rust の操作や設定の比較元。比較対象の固定コミットから MIT 全文を確認した。FGA の画像テンプレート、利用者提供の画面、Tesseract のデータは比較元リポジトリの素材。任意の素材候補検索は、利用者が指定した固定版 drawable の素材画像97件をローカルで照合する。対応表と SHA-256 のみ同梱し、画像は同梱しない。登録候補にはユーザーの戦利品画面を使う。周回中の認識に FGA の画像や Tesseract は不要。 [LICENSE][fga-license] · [画像と OCR の配置][fga-assets] |
| mirroir-mcp | Swift の別プロセス。固定版 `Package.swift` は外部 Swift パッケージを宣言せず、準備スクリプトは `MIRROIR_DISABLE_EMBACLE=1` を指定する。高速版を扱う場合は実際に適用した差分も照合する。 [LICENSE][mirror-license] · [Package.swift][mirror-package] · [高速版の差分](../../scripts/mirror-fast.patch) |
| Rust 依存関係 | `Cargo.lock` と対象プラットフォームから、直接・推移依存を解決した。表のライセンス欄は Cargo マニフェストの宣言で、ビルド時にだけ使う crate も一覧に含む。付属の通知はキャッシュ内のファイル名で確認した。 [Cargo.lock](../../Cargo.lock) |
| SQLite | `rusqlite` の `bundled` が `libsqlite3-sys` 同梱の SQLite をコンパイルする。キャッシュ内 `sqlite3/sqlite3.c` のヘッダは 3.53.2。Rust バインディングの MIT と、SQLite が公開する public domain の表明を参照する。 [libsqlite3-sys 0.38.2 のソース][sqlite-source] · [SQLite の著作権表示][sqlite-license] |
| ONNX Runtime | Apple Silicon 向けの pyke 1.24.2 アーカイブを取得し、`ort-sys` 2.0.0-rc.12 の `dist.txt` にある SHA-256 と照合した。アーカイブの内容は `libonnxruntime.a` 1 件。Microsoft 1.24.2 の `LICENSE` と `ThirdPartyNotices.txt`、pyke ビルド元の `LICENSE` は固定コミットから別途取得した。 [既定アーカイブ一覧][ort-dist] · [ONNX Runtime 1.24.2 LICENSE][ort-license] · [第三者通知][ort-notices] · [pyke LICENSE][pyke-license] |

PP-OCRv6 の出典は、Mash の一般通知にある PP-OCRv4 の記載とは別に、固定版のモデル専用ファイルで確認した。Mash の `sources.json` は [RapidOCR 3.10.0][rapidocr] と Apache-2.0 を記載し、辞書の出典を ONNX の文字メタデータと説明する。認識・検出モデルは `MODEL_LICENSES.md` にも同じハッシュがある。PaddlePaddle の公式モデルカードにも Apache-2.0 の表示がある。 [Mash モデル通知][model-notice] · [取得元・ハッシュ][model-sources] · [同梱 LICENSE][model-license] · [認識モデルカード][rec-card] · [検出モデルカード][det-card]。

| Mash のファイル | 用途 | SHA-256 |
| --- | --- | --- |
| `PP-OCRv6_rec_small.onnx` | Rust の OCR 推論 | `6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884` |
| `PP-OCRv6_small_rec_dict.txt` | Rust の文字辞書 | `118d0f0714ad2a37668c23d6541f2c3feb65b8214041265b567f7fd5b3365d8e` |
| `PP-OCRv6_det_small.onnx` | 準備スクリプトが存在を検査 | `090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f` |

## crate キャッシュに付属しない通知

`block2` 0.6.2、`dispatch2` 0.3.1、`objc2` 0.6.5、`objc2-encode` 4.1.0 は、Cargo キャッシュの `.cargo_vcs_info.json` から上流コミットを特定した。4 件の `LICENSE.md` は同じ内容で、crate ごとのライセンス選択肢と Apple SDK に関する注記を記載している。SPDX の固定版から MIT、Apache-2.0、Zlib の標準文面も取得した。SPDX 文面の著作権欄はひな形なので、上流の帰属表示を確認する際は crate の資料を参照する。 [block2][block2] · [dispatch2][dispatch2] · [objc2][objc2] · [objc2-encode][objc2-encode] · [SPDX ライセンス文面][spdx]

`gh attestation verify --owner pykeio` で、アーカイブの署名付き証明が pyke のビルドコミットを指すことを確認した。そのビルド手順は Microsoft のリリースブランチを取得し、pyke のパッチを適用する。証明から確認できるのはビルド手順のコミットまで。 [ビルド手順][pyke-build]

## 配布前の未確認項目

- `vision/skill-level.png` は Git で追跡中の 30×19 PNG で、Rust の実行ファイルへの埋め込みは廃止した。既存のソース環境ではファイルのハッシュを確認して読み込む。導入コミットと用途は確認できた。元画像の入手元と配布条件は未確認のため、この画像を含むソースやバイナリの配布判定は保留する。 [画像](../../vision/skill-level.png) · [読取箇所](../../src/native_vision/animation.rs) · [導入コミット](https://github.com/kyouyap/fgo-farming-automation/commit/88e334c05770497195c0f9c727c94dfaa3db8746)
- ゲームの画面、切り出し画像、カタログの再配布条件は確認できていない。ランタイムが読む固定版 Mash の画像と利用者が登録した手本はローカルで参照する。 [Mash のゲーム素材の記載][mash-notices] · [画像登録手順](../../README.md#画像を登録する)
- 配布候補では Apple SDK 由来の部分と crate の帰属表示、ONNX Runtime のビルド時パッチ・依存物に対応する通知を、実際の同梱物に照らして確認する。

## ローカルで照合する

準備済みの固定版 Mash と mirroir-mcp、Rust ツールチェーン、Cargo キャッシュを使う。監査だけに Python 3 が必要。FGA のソースは固定コミットの Git オブジェクトを取得する。Cargo キャッシュが空の場合は `cargo fetch --locked --target aarch64-apple-darwin` で補う。

```sh
git init --bare .local/fga-notice
git -C .local/fga-notice config remote.origin.url https://github.com/Fate-Grand-Automata/FGA.git
git -C .local/fga-notice fetch --filter=blob:none --depth=1 --no-tags origin 972ff4c3469a2122da49054bb7210c29f15aa994
git -C .local/fga-notice show 972ff4c3469a2122da49054bb7210c29f15aa994:LICENSE > /dev/null
python3 scripts/audit_notices.py --fetch-notices > .local/notice-audit.md
```

`--fetch-notices` は通知原文と圧縮アーカイブを `.local/notice-sources/` に取得し、SHA-256 を確認してから保存する。以降はオプションを外すとオフラインで再照合できる。アーカイブは読み取りだけで、ライブラリは展開保存しない。

監査結果には上流通知、Cargo の解決結果、OCR ファイルのバイト数とハッシュ、Git で追跡中の該当拡張子のファイルが含まれる。保存画面や画面登録ディレクトリは走査しない。キャッシュ不足、SHA-256 不一致、固定版または OCR の照合に失敗すると終了コード 1 を返す。

[mash-license]: https://github.com/ZaiZheTingDun/mash-app/blob/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/LICENSE
[mash-notices]: https://github.com/ZaiZheTingDun/mash-app/blob/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/THIRD_PARTY_NOTICES
[fga-license]: https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/LICENSE
[fga-assets]: https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/docs/agents/servers-and-assets.md
[mirror-license]: https://github.com/jfarcand/mirroir-mcp/blob/065777deb497f4f2b2da018e0cb7ebfc30a34d47/LICENSE
[mirror-package]: https://github.com/jfarcand/mirroir-mcp/blob/065777deb497f4f2b2da018e0cb7ebfc30a34d47/Package.swift
[sqlite-source]: https://docs.rs/crate/libsqlite3-sys/0.38.2/source/sqlite3/sqlite3.c
[sqlite-license]: https://www.sqlite.org/copyright.html
[ort-dist]: https://docs.rs/crate/ort-sys/2.0.0-rc.12/source/build/download/dist.txt
[ort-license]: https://github.com/microsoft/onnxruntime/blob/058787ceead760166e3c50a0a4cba8a833a6f53f/LICENSE
[ort-notices]: https://github.com/microsoft/onnxruntime/blob/058787ceead760166e3c50a0a4cba8a833a6f53f/ThirdPartyNotices.txt
[rapidocr]: https://pypi.org/project/rapidocr/3.10.0/
[model-notice]: https://github.com/ZaiZheTingDun/mash-app/blob/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/sidecar/cv-runtime/models/MODEL_LICENSES.md
[model-sources]: https://github.com/ZaiZheTingDun/mash-app/blob/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/sidecar/cv-runtime/models/sources.json
[model-license]: https://github.com/ZaiZheTingDun/mash-app/blob/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/sidecar/cv-runtime/models/LICENSE
[rec-card]: https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx
[det-card]: https://huggingface.co/PaddlePaddle/PP-OCRv6_small_det_onnx
[pyke-license]: https://github.com/pykeio/ort-artifacts/blob/f267947bba782f315bd667b9b2a607ab51363445/LICENSE
[pyke-build]: https://github.com/pykeio/ort-artifacts/blob/f267947bba782f315bd667b9b2a607ab51363445/src/build.ts
[block2]: https://github.com/madsmtm/objc2/blob/b4167b582b2f75f9a1be75495c41b765344fd03c/LICENSE.md
[dispatch2]: https://github.com/madsmtm/objc2/blob/8852b424193ca41602281b3d7540d7c8ed51e49a/LICENSE.md
[objc2]: https://github.com/madsmtm/objc2/blob/d7d2fa23ceaa5e6096c923b081040e5d81b3b9df/LICENSE.md
[objc2-encode]: https://github.com/madsmtm/objc2/blob/8d214f5477365ffcbcbb7de058c86ed9a518efb7/LICENSE.md
[spdx]: https://github.com/spdx/license-list-data/tree/d46e94e2c78ceede1cfc63cfa0396472d2798d4c/text
