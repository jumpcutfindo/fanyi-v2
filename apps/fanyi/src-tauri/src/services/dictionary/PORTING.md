# Dictionary core porting notes (S2-7)

Port of the read-only dictionary behavior in
`apps/fanyi/src/main/services/dictionary.ts` (`pinyin-pro` 3.27.0 and
`fuse.js` 7.1.0), using `pinyin_pro` 3.29.4 for pinyin conversion. Decisions
and accepted differences are owned by
[ADR 0003](../../../../docs/adr/0003-dictionary-in-rust.md).

## API mapping

| Electron/Node                                      | Rust                                                                             |
| -------------------------------------------------- | -------------------------------------------------------------------------------- |
| `initDefaultDictionary` regex parse                | `parse_cedict`, `parse_cedict_line`                                              |
| `rawEntriesToMap`                                  | `build_dictionary`, `convert_definition_pinyin`, `definition_links`              |
| `pinyin.convert(..., numToSymbol)`                 | `pinyin::convert_num_to_symbol` (`pinyin_pro::convert::convert_array`)           |
| `listDictionaries`                                 | `LoadedDictionary::minimal`, `DictionaryService::list_dictionaries`              |
| `getDictionaryEntries`, `getDictionaryEntry`       | `LoadedDictionary::get_entries`, `get_entry`, `DictionaryService::entry_of_word` |
| `searchDictionaries`, `getDictionariesFromOptions` | `LoadedDictionary::search`, `selects_default`, `search::search_documents`        |
| `new Fuse(allEntries, options)`                    | `search::BitapSearch`, `SearchDocument`, `SearchField`                           |

## Test mapping

Electron tests in `src/main/services/dictionary.test.ts` stay unchanged. The
Rust tests in `services/dictionary/` cover the read-only subset with focused
resolutions and expected-result fixtures:

- `pinyin.rs`: number-to-tone-mark conversion, neutral tones, key-priority
  quirks, and casing.
- `mod.rs`: CEDICT parsing, malformed lines, `variant of` handling,
  duplicates, definition conversion/links, lookup fallback/deduping, JS
  object-key ordering, options validation, lazy/concurrent service loading,
  missing/corrupt errors, and `DictionaryMinimal`/`DictionaryEntry` JSON shapes.
- `tests/fixtures/dictionary_sample_expected.json`: full entry/search
  expected results on `dictionary_sample.u8`.
- `tests/fixtures/dictionary_real_expected.json`: fixed query expected results
  on the real 123596-line CEDICT file (word count 117392 after skipping
  variants).
- `search.rs`: normalization, exact match, typo/score ordering.

## Deliberate differences and preserved quirks

- Deliberate: `space: "specific"` with `dictionaryId: "default"` returns the
  default dictionary (Electron returned `[]` because it only checked local
  dictionaries). Unknown ids still return `[]`; missing/empty ids still use
  the default.
- Deliberate: dates are ISO strings on the Rust wire and the renderer facade
  revives them to `Date`; an empty/corrupt CEDICT file is an explicit error.
- Preserved: numeric pinyin queries such as `ni3 hao3` do not match converted
  pinyin; definition pinyin replacement targets the first literal occurrence
  across the whole definitions string; `variant of` rows stay searchable as
  raw rows but are absent from the word map; result order follows JS
  array-index key ordering for numeric simplified words; `pinyin-pro` tone-key
  priority (for example `lve4` -> `lvè`) is kept.
- Accepted: Unicode NFD combining-mark stripping may differ from Fuse's
  explicit diacritic range list for exotic scripts outside CEDICT/Latin text.

## Verification

- `pnpm check` passed (lint, format:check, typecheck:node, typecheck:py,
  build:app, Vitest 126 tests, pytest 14 tests).
- `pnpm check:rust` passed (fmt, clippy `-D warnings`, 84 Rust tests).
- Windows Tauri dev smoke: CEDICT page showed 117392 words; Chinese, English,
  and pinyin searches returned results; entry view opened; Tauri process tree
  had no Python/`fanyi_ocr` child; production `%APPDATA%/fanyi` unchanged.
