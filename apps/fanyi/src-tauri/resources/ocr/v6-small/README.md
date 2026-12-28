# PP-OCRv6 small runtime models

Bundled OCR assets for the native Tauri OCR service (see
[ADR 0005](../../../../../../docs/adr/0005-native-ocr.md)).

| File                      | Purpose                            | SHA-256                                                            |
| ------------------------- | ---------------------------------- | ------------------------------------------------------------------ |
| `PP-OCRv6_small_det.mnn`  | Text detection (MNN, FP16)         | `2c6277abbbddb4c77a790f4650cdd7f8ab33512db38fac372ed5471538070619` |
| `PP-OCRv6_small_rec.mnn`  | Text recognition (MNN, FP16)       | `ed59cc294fe2d564bd64f929b5356b70abd0977f99e7e60e3b08cfeef4ef72be` |
| `ppocr_keys_v6_small.txt` | PP-OCRv6 small recognition charset | `b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d` |

The models are the pre-converted PP-OCRv6 small MNN files distributed in the
`models/` directory of
[zibo-chen/rust-paddle-ocr](https://github.com/zibo-chen/rust-paddle-ocr)
(`ocr-rs` 2.4.1). They were converted from PaddleOCR PP-OCRv6 small
(`PP-OCRv6_small_det`, `PP-OCRv6_small_rec`, and the matching charset) with the
converter in that repository.

The three model files and charset are **not committed**: `scripts/provision-rust.mjs`
(also run by `pnpm setup:rust` / `pnpm check:rust`) downloads them from the
pinned `ocr-rs` v2.4.1 commit, verifies the SHA-256 values above, and writes
them into this directory. This metadata, `README.md`, and the checksums stay
tracked in git while the downloaded payloads are gitignored.

PP-OCRv6 small covers Simplified Chinese, Traditional Chinese, English,
Japanese, and 46 Latin-script languages including Finnish. Future
script-specific language packs (Korean, Cyrillic, Arabic, Devanagari, Thai,
Greek, etc.) should add a profile directory here with a PP-OCRv5 recognizer and
charset and reuse the shared detector.

## Attribution and license

- PaddleOCR models and charsets: Apache-2.0,
  <https://github.com/PaddlePaddle/PaddleOCR>.
- MNN-converted model assets: Apache-2.0,
  <https://github.com/zibo-chen/rust-paddle-ocr>.

The Apache License 2.0 text is in
[`../LICENSE-APACHE-2.0.txt`](../LICENSE-APACHE-2.0.txt).
