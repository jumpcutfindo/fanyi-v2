# OCR assets and runtime attribution

Fanyi's native Tauri OCR uses these Apache-2.0 components:

| Component                    | Use                                                | Source                                                                                         |
| ---------------------------- | -------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `ocr-rs` 2.4.1               | Rust OCR pipeline wrapping PaddleOCR models on MNN | <https://github.com/zibo-chen/rust-paddle-ocr>                                                 |
| MNN (prebuilt `dev` release) | CPU inference runtime, statically linked           | <https://github.com/alibaba/MNN>, prebuilt assets <https://github.com/zibo-chen/MNN-Prebuilds> |
| PaddleOCR PP-OCRv6 small     | Detection/recognition models and charset           | <https://github.com/PaddlePaddle/PaddleOCR>                                                    |

All are licensed under the Apache License, Version 2.0; the license text is in
[`LICENSE-APACHE-2.0.txt`](./LICENSE-APACHE-2.0.txt). Model file checksums and
details are in [`v6-small/README.md`](./v6-small/README.md).

The MNN prebuilt archive is downloaded by `scripts/provision-rust.mjs` and
verified against a pinned SHA-256 before extraction into the gitignored
`apps/fanyi/src-tauri/.rust-deps` cache.
