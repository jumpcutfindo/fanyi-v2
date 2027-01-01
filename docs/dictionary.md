# Dictionaries

Dictionary parsing, search, local dictionary CRUD, and OCR segmentation live
in the Rust core under `apps/fanyi/src-tauri/src/services/dictionary/`
(`mod.rs`, `local.rs`, `pinyin.rs`, `search.rs`, `tokenizer.rs`). The renderer
never holds the CEDICT corpus or derived indexes. The decision and detailed
semantics are recorded in
[adr/0003-dictionary-in-rust.md](./adr/0003-dictionary-in-rust.md).

## CEDICT core

- Parse `cedict_ts.u8` lines (`traditional simplified [pinyin] /definitions/`),
  skipping comments, blank lines, malformed lines, and `variant of` entries in
  the lookup word map while keeping raw rows searchable.
- Convert numeric pinyin to tone-marked CEDICT pinyin in entries and bracketed
  definition tokens with `pinyin_pro` 3.29.4 (`NumToSymbol`).
- Split definitions on `/` and link CJK runs with UTF-16 offsets.
- Dev reads `apps/fanyi/public/cedict_ts.u8`; production reads
  `resource_dir()/cedict_ts.u8` bundled via `tauri.conf.json`. Loading is lazy
  and runs in the background in a blocking task; missing/corrupt CEDICT files
  return clear errors. The default dictionary metadata is `Default (CEDICT)`
  with 117392 words.

## Local dictionaries

- Stored as `<app_data_dir>/dictionaries/<id>.json` (dev uses
  `<data_dir>/fanyi-dev`). Each file is camelCase JSON with `id`, `name`,
  `rawEntries` (entries with `id`, `simplified`, `traditional`, `pinyin`, and
  slash-delimited `definitions`), optional `url`, and RFC 3339
  `createdOn`/`modifiedOn` timestamps.
- Create the directory when missing; skip invalid or corrupt files with a log
  message naming the file; reject duplicate ids; never fail app startup because
  of one bad local file. Validate dates with `time`; generate ids/timestamps
  with `uuid` and `time`.
- Local entries pass through the same pipeline as CEDICT: lowercase and convert
  pinyin, convert bracketed definition pinyin, split definitions, compute links,
  skip `variant of` rows from the lookup word map, merge duplicate simplified
  entries, and tag definitions with the local dictionary name and `custom`
  type.
- Mutations persist pretty JSON and update `modifiedOn`; local changes update
  search indexes and the tokenizer before the command returns. Failed file
  writes leave the previous snapshot in place. Entry create/update report
  `success`, `duplicate`, or `error` statuses; dictionary update/delete and
  entry delete return errors when the target id is missing.

## Lookup, search, and segmentation

- `get_dictionaries` returns the default plus local dictionaries with current
  word counts. `get_dictionary_entry_of_word` merges definitions in
  default-then-local order and falls back to individual characters when a word
  is absent. Dates cross the command boundary as ISO strings and the renderer
  facade revives them to `Date`, including create/update responses.
- `search_dictionaries` uses `frizbee` 0.13.0 Smith-Waterman fuzzy matching
  over a normalized haystack per entry (traditional, simplified, pinyin,
  definitions), case/diacritic-insensitive, up to one typo per four query
  characters (capped at two), with a minimum-score filter. Matching runs in
  parallel; results sort by descending score then original order. Supports
  empty queries and `offset`/`limit` pagination. `space: "specific"` with
  `dictionaryId: "default"` searches the default dictionary, local ids search
  only that local dictionary, and unknown ids return `[]`; a missing id falls
  back to the default. Numeric pinyin queries such as `ni3 hao3` do not match
  converted pinyin; queries use tone marks or plain letters.
- Segmentation uses `jieba-rs` 0.12.1 (MIT, default-dict feature). The
  tokenizer is built lazily off the Tauri runtime from the embedded jieba
  dictionary plus every dictionary headword (traditional and simplified,
  default and local) with a frequency boost so dictionary words win over
  conflicting embedded phrases. Added local words call `add_word`
  incrementally; removals make the next segmentation rebuild.
- `services/translator.rs` composes OCR and dictionary services:
  `perform_ocr_with_screenshot` stores segmented tokens in
  `ocrResult.segmented_text` and fills strongly typed `DictionaryEntry`
  translations from dictionary lookup across default and local dictionaries.

## Commands and tests

Commands: `get_dictionaries`, `search_dictionaries`,
`get_dictionary_entry_of_word`, `create_dictionary`, `update_dictionary`,
`delete_dictionary`, `create_dictionary_entry`, `update_dictionary_entry`,
`delete_dictionary_entry`. Dictionary payloads validate non-empty names and safe
ids; entry payloads validate required words/pinyin and at least one definition.

Rust tests cover CEDICT parsing, fixture search/lookup expectations, real-CEDICT
word counts/queries, pinyin conversion, definition links, local JSON
loading/validation, corrupt-file handling, CRUD persistence with reloads,
scoped search, tokenizer updates, and OCR segmentation/translations. Vitest
covers the renderer facade and dictionary UI queries. Manual verification steps
are in [testing/README.md](./testing/README.md).
