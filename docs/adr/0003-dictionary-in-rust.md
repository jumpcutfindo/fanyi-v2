# ADR 0003: Dictionary engine in Rust

Status: Accepted; read-only CEDICT core implemented in S2-7. Local dictionary
CRUD and OCR dictionary integration remain for S2-8.

## Context

The Tauri host owns dictionary data and search in Rust so the webview does not
hold or index the ~10 MB CEDICT corpus and the application keeps a single
runtime. Dictionary data includes CEDICT entries, processed definitions with
links, pinyin conversion, lookup, and fuzzy search. Local dictionaries will
live as per-dictionary JSON files under `<app_data_dir>/dictionaries`.

## Decision

Keep the dictionary engine in `src-tauri/src/services/dictionary/`
(`mod.rs`, `pinyin.rs`, `search.rs`). Split it into a read-only CEDICT core
(S2-7: default CEDICT loading, search, expected-result fixtures) and a later
CRUD slice (S2-8: local dictionaries, entry CRUD, and OCR dictionary/tokenizer
integration).

- Parse `cedict_ts.u8` lines (`traditional simplified [pinyin] /definitions/`),
  skipping malformed lines, comments, and `variant of` entries in the lookup
  word map while keeping raw rows searchable. Split definitions on `/`, link
  CJK runs with UTF-16 offsets, and convert numeric pinyin in entries and
  bracketed definition tokens with `pinyin_pro` 3.29.4 (`NumToSymbol`).
- Search with `frizbee` 0.13.0 Smith-Waterman fuzzy matching over a normalized
  haystack per entry (traditional, simplified, pinyin, definitions), using
  case/diacritic-insensitive normalization, up to one typo per four query
  characters (capped at two), and a minimum-score filter that requires the
  query's per-character match score minus one mismatch penalty per allowed
  typo. Matching runs in parallel; results sort by descending score then
  original order. Support empty queries, `all`/`specific` dictionary scope,
  and offset/limit pagination.
- Load lazily and in the background on a blocking task; stay thread-safe and
  never block Tauri startup. Return clear errors for missing or corrupt files.
  Dev reads `../public/cedict_ts.u8` relative to the crate manifest;
  production reads `resource_dir()/cedict_ts.u8`, bundled through
  `tauri.conf.json`.
- Expose `get_dictionaries`, `search_dictionaries`, and
  `get_dictionary_entry_of_word`. Dates cross the command boundary as ISO
  strings and the renderer facade revives them to `Date`.

## Consequences

- Pinyin conversion uses `pinyin_pro` and produces tone-marked CEDICT pinyin,
  including neutral-tone tokens and vowel-priority behavior (`lve4` → `lvè`).
  Expected-result fixtures cover a focused CEDICT file and a small set of
  real-CEDICT queries.
- Numeric pinyin queries such as `ni3 hao3` do not match converted pinyin;
  queries use tone marks or plain letters. `space: "specific"` with
  `dictionaryId: "default"` searches the default dictionary; unknown ids
  return `[]`, and a missing id falls back to the default. Fuzzy matching is
  subsequence-based, so short queries can also match sequences inside long
  definitions; the minimum-score filter keeps result sets bounded.
- Missing or empty CEDICT files are explicit errors. Diacritic stripping uses
  Unicode NFD combining marks, which is equivalent for CEDICT pinyin and
  Latin text.
- Local dictionaries remain JSON files under `<app_data_dir>/dictionaries`.
  Dictionary changes update OCR directly in Rust when the dictionary and OCR
  paths are integrated in S2-8.
- A single process owns dictionary data and search; no separate runtime is
  needed and the CEDICT corpus and derived maps stay out of the webview.
