# Local dependencies

- [Mash](https://github.com/ZaiZheTingDun/mash-app) — original code under MIT. See `.local/upstream/mash/LICENSE` and `.local/upstream/mash/THIRD_PARTY_NOTICES` for third-party resources. The Rust integration compiles selected source from the pinned checkout. Keep its notices with any compiled distribution.
- [mirroir-mcp](https://github.com/jfarcand/mirroir-mcp) — Apache-2.0. See `.local/upstream/mirror/LICENSE`. Built separately, invoked as a subprocess.

- [ort](https://github.com/pykeio/ort) provides Rust bindings for [ONNX Runtime](https://github.com/microsoft/onnxruntime). Preserve the runtime license and third-party notices with any distribution. The PP-OCRv6 model and dictionary are loaded from the pinned Mash checkout.

This project targets personal local use. No redistribution rights to game content, catalog data or models are assumed. User screenshots, templates, models and upstream checkouts stay outside Git.

## Mash license
MIT License

Copyright (c) 2026 ZaiZheTingDun

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Fate/Grand Automata

Reference implementation at https://github.com/Fate-Grand-Automata/FGA/tree/972ff4c3469a2122da49054bb7210c29f15aa994.
The following notice covers the upstream code. It does not establish permission to redistribute game images or OCR weights.

MIT License

Copyright (c) 2017 Jerry Ho 何建霖

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Offline recognition tools

- The Rust `png` crate 0.18.1 is available under MIT or Apache-2.0. Retain the applicable license and notices when distributing a build.
- Tesseract is invoked separately for offline OCR. The installed engine is licensed under Apache-2.0. Language data (`eng`, `jpn`) is supplied by the local installation. Check the origin and terms of the exact traineddata files before distribution.
- JP button and bond templates remain in the user-provided local Mash checkout. The Rust binaries read them at runtime. This repository grants no rights to redistribute them.
