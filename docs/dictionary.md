# Dictionaries

CEDICT parsing, local dictionary CRUD, search, and OCR segmentation live in
the Rust core under `src/tauri/src/services/dictionary/`; the renderer never
holds the CEDICT corpus or derived indexes. The decision, file format,
matching and segmentation semantics, and compatibility constraints are
recorded in [ADR 0003](./adr/0003-dictionary-in-rust.md).

Implementation and tests live in that module. Manual smoke steps are in
[testing/README.md](./testing/README.md#manual-tauri-dictionary-verification);
attribution and shipped licenses are in
[packaging.md](./packaging.md#third-party-notices-and-licenses).
