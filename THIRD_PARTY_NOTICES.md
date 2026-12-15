# Third-party notices

The local build compiles selected Mash Rust functions and constants from a pinned checkout. Mash identifies its original code as MIT. Its third-party notice gives separate terms for game-derived material. [Mash license](https://github.com/ZaiZheTingDun/mash-app/blob/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/LICENSE) · [Mash third-party notice](https://github.com/ZaiZheTingDun/mash-app/blob/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/THIRD_PARTY_NOTICES).

The mirroir-mcp executable runs as a separate process. The optional fast build applies [our patch](scripts/mirror-fast.patch) to its pinned source. The upstream license is Apache-2.0, copyright 2026 Async-IO.org. [mirroir-mcp license](https://github.com/jfarcand/mirroir-mcp/blob/065777deb497f4f2b2da018e0cb7ebfc30a34d47/LICENSE).

The Rust OCR code uses `ort` and `ort-sys` 2.0.0-rc.12, each declared MIT OR Apache-2.0. The default Apple Silicon build links pyke's ONNX Runtime 1.24.2 archive. The pinned Mash model records attribute the PP-OCRv6 recognition weights and dictionary to RapidOCR 3.10.0 and list Apache-2.0. [ort license files](https://docs.rs/crate/ort/2.0.0-rc.12/source/) · [ort-sys archive list](https://docs.rs/crate/ort-sys/2.0.0-rc.12/source/build/download/dist.txt) · [ONNX Runtime license](https://github.com/microsoft/onnxruntime/blob/v1.24.2/LICENSE) · [ONNX Runtime notices](https://github.com/microsoft/onnxruntime/blob/v1.24.2/ThirdPartyNotices.txt) · [Mash model notice](https://github.com/ZaiZheTingDun/mash-app/blob/8a8ea31626ba65e88f23d1d7493f536c7bf524e8/sidecar/cv-runtime/models/MODEL_LICENSES.md).

See the [dependency and asset audit](docs/epic2/notices.md) for the local verification command, the tracked skill-level image, and the evidence still needed for distribution.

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

The MIT notice below covers the FGA code used as a behavioral reference and the material identifier mapping derived from ImageLoader.kt. The optional offline material preview reads user-supplied icons from the pinned FGA drawable directory. It ships only identifier names and SHA-256 hashes. No FGO image rights are granted by the code license. [Pinned FGA license](https://github.com/Fate-Grand-Automata/FGA/blob/972ff4c3469a2122da49054bb7210c29f15aa994/LICENSE).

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
