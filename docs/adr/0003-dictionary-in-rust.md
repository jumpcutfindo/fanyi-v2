# ADR 0003: Port dictionary logic to Rust

Status: Accepted; read-only CEDICT core implemented in S2-7. Local dictionary
CRUD and OCR dictionary integration remain for S2-8. Electron's
`src/main/services/dictionary.ts` stays until cutover.

## Context

Under Electron, dictionary logic runs in Node: CEDICT parsing, pinyin
conversion with `pinyin-pro`, definition linking, Fuse.js search, zod
validation, per-dictionary JSON files, and `entry_change` notifications to the
Python OCR sidecar. Tauri has no Node runtime in the core.

## Decision

Port the dictionary service to Rust in Stage 2, split into a read-only slice
(S2-7: default CEDICT loading, search, expected-result fixtures) and a later
CRUD slice (S2-8: local dictionaries, entry CRUD, and OCR dictionary/tokenizer
integration). Do not keep a Node dictionary sidecar and do not move dictionary
search into the renderer.

S2-7 lives in `src-tauri/src/services/dictionary/` (`mod.rs`, `pinyin.rs`,
`search.rs`). It parses `cedict_ts.u8` with the Electron line grammar, builds
the simplified-keyed word map (skipping `variant of` entries while keeping
raw rows searchable), converts numeric pinyin inside entries and bracketed
definitions, extracts CJK definition links with UTF-16 offsets, and serves
`get_dictionaries`, `search_dictionaries`, and `get_dictionary_entry_of_word`.
Loading is lazy and background-started, thread-safe, and never blocks Tauri
startup; dev reads `../public/cedict_ts.u8` relative to the crate manifest and
production reads `resource_dir()/cedict_ts.u8`, bundled via
`tauri.conf.json`. Missing or corrupt files return explicit command errors.
Search ports Fuse.js 7.1.0's Bitap scoring for the fixed configuration
(threshold 0.2, four weight-1 keys, location 0, distance 600, ignore
diacritics, field-length norm, stable score sort) rather than a lookalike
matcher.

## Consequences

- Pinyin conversion uses `pinyin_pro` 3.29.4 (`pinyin_pro::convert` with
  `NumToSymbol`) and matches the Electron `pinyin-pro` 3.27.0 output for all
  1598 unique CEDICT pinyin tokens, including neutral tones and key-priority
  quirks (`lve4` → `lvè`); uppercase definitions are lowercased by callers as
  before. Expected-result fixtures cover a focused CEDICT file and a small
  real-CEDICT query set.
- Search matches Electron behavior intentionally, including that numeric
  pinyin queries such as `ni3 hao3` do not match converted pinyin (queries
  should use tone marks or plain letters) and that raw `variant of` rows can
  contribute fallback character entries.
- Deliberate differences: `space: "specific"` with `dictionaryId: "default"`
  searches the default dictionary (Electron only checked local dictionaries
  and returned nothing, which made the default entry in the dictionary picker
  show an empty list); unknown ids still return `[]`, and a missing id still
  falls back to the default. `getDictionaries` sends ISO date strings over
  JSON and the renderer facade revives them to `Date`, matching the Electron
  IPC shape. An empty/corrupt CEDICT file is an explicit error instead of an
  empty dictionary. Diacritic stripping uses Unicode NFD combining marks
  rather than Fuse's explicit range list; this is equivalent for CEDICT
  pinyin/Latin text and may differ for exotic scripts.
- Local dictionaries remain JSON files under
  `<app_data_dir>/dictionaries`, matching the Electron location.
- `entry_change` calls the OCR supervisor directly in Rust instead of crossing
  a process boundary.
- A Node sidecar is avoided (no extra runtime and memory cost); moving ~10 MB
  CEDICT and derived maps into the webview is avoided (keeps Stage 1 memory
  gains).
