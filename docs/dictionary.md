# Dictionaries

CEDICT parsing, local dictionary CRUD, search, and OCR segmentation live in
the Rust core under `src/tauri/src/services/dictionary/`; the renderer never
holds the CEDICT corpus or derived indexes. The decision, file format,
matching and segmentation semantics, and compatibility constraints are
recorded in [ADR 0003](./adr/0003-dictionary-in-rust.md).

Word-details lookups live behind a provider boundary in
`src/tauri/src/services/word_details/`: the renderer asks the Rust command for
normalized definitions, readings, examples, and source metadata and never calls
a dictionary provider directly. OtterDict is the first provider and is queried
by the selected entry's simplified form with `locale=en`; its examples may be
generated and are attributed as OtterDict examples, with dictionary data
credited to CC-CEDICT / OtterDict. Provider-specific response fields stay
inside that module.

Implementation and tests live in that module. Manual smoke steps are in
[testing/README.md](./testing/README.md#manual-tauri-dictionary-verification);
attribution and shipped licenses are in
[packaging.md](./packaging.md#third-party-notices-and-licenses).
