# OCR

OCR runs in-process in the Tauri Rust core using `ocr-rs` with the static MNN
runtime and bundled PP-OCRv6 small models; there is no external OCR process.
The decision, model-profile rationale, provisioning, licensing, and platform
constraints are recorded in [ADR 0005](./adr/0005-native-ocr.md).

Implementation and lifecycle behavior live in `src/tauri/src/services/ocr.rs`
and `src/tauri/src/services/translator.rs` with their tests. Packaging and
resource layout are in [packaging.md](./packaging.md); manual smoke steps are
in [testing/README.md](./testing/README.md#manual-tauri-native-ocr-verification).
