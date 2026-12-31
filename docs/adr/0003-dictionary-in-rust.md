# ADR 0003: Dictionary engine in Rust

Status: Accepted; implemented in S2-7 (CEDICT core and search) and S2-8 (local
dictionaries, CRUD, and OCR dictionary integration).

## Context

The Tauri host owns dictionary data and search in Rust so the webview does not
hold or index the ~10 MB CEDICT corpus and the application keeps a single
runtime. Dictionary data includes CEDICT entries, local dictionaries, processed
definitions with links, pinyin conversion, lookup, fuzzy search, and
dictionary-aware Chinese segmentation for OCR. Local dictionaries live as
per-dictionary JSON files under `<app_data_dir>/dictionaries`.

## Decision

Keep the dictionary engine in `src-tauri/src/services/dictionary/`
(`mod.rs`, `local.rs`, `pinyin.rs`, `search.rs`, `tokenizer.rs`).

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
  never block Tauri startup. Return clear errors for missing or corrupt CEDICT
  files. Dev reads `../public/cedict_ts.u8` relative to the crate manifest;
  production reads `resource_dir()/cedict_ts.u8`, bundled through
  `tauri.conf.json`.
- Store local dictionaries as `<app_data_dir>/dictionaries/<id>.json` (dev uses
  the isolated `fanyi-dev` directory). Each file is camelCase JSON with `id`,
  `name`, `rawEntries` (entries with `id`, `simplified`, `traditional`,
  `pinyin`, and slash-delimited `definitions`), optional `url`, and RFC 3339
  `createdOn`/`modifiedOn` timestamps. Create the directory when missing, skip
  invalid or corrupt files with a clear log message naming the file, reject
  duplicate ids, and never fail app startup because of one bad local file.
  Validate ISO dates with `time` and generate ids/timestamps with `uuid` and
  `time`.
- Process local entries through the same pipeline as CEDICT: lowercase and
  convert numeric pinyin, convert bracketed definition pinyin, split
  definitions, compute links, skip `variant of` rows from the lookup word map,
  merge duplicate simplified entries, and tag definitions with the local
  dictionary name and `custom` type.
- Expose `get_dictionaries`, `search_dictionaries`,
  `get_dictionary_entry_of_word`, `create_dictionary`, `update_dictionary`,
  `delete_dictionary`, `create_dictionary_entry`, `update_dictionary_entry`,
  and `delete_dictionary_entry`. Dates cross the command boundary as ISO
  strings and the renderer facade revives them to `Date`, including create and
  update responses. Dictionary payloads validate non-empty names and safe ids;
  entry payloads validate required words/pinyin and at least one definition,
  returning `success`, `duplicate`, or `error` statuses where the renderer
  expects entry mutation results. Persist mutations as pretty JSON to
  `<dictionaries_dir>/<id>.json` and update `modifiedOn`.
- Keep dictionary state as a thread-safe snapshot swapped under a serialized
  async gate after blocking file and index work. `get_dictionaries` returns
  default plus local dictionaries with current word counts; search and lookup
  operate across default and local dictionaries, merging definitions in
  default-then-local order, falling back to individual characters when a word
  is absent, and applying `space: "specific"` to the default id or a matching
  local id (unknown ids return `[]`). Local changes update search indexes and
  the tokenizer before the command returns.
- Segment OCR text with `jieba-rs` 0.12.1 (MIT, default-dict feature). Build
  the tokenizer lazily in a blocking task from the embedded jieba dictionary
  plus every dictionary headword (traditional and simplified, default and
  local) with a frequency boost so dictionary words win over conflicting
  embedded multi-character entries. Added local words call `add_word`
  incrementally; removals make the next segmentation rebuild.
  `pinyin_pro`, `frizbee`, and `jieba-rs` are MIT-licensed; attribution and
  license texts ship in `resources/THIRD-PARTY-NOTICES.md` and
  `resources/licenses/`.
  `services/translator.rs` composes the OCR and dictionary services without
  coupling them: its `TranslatorService` and `perform_ocr_with_screenshot`
  command concatenate recognized item texts, store the segmented tokens in
  `ocrResult.segmented_text`, and fill strongly typed
  `translations: Vec<DictionaryEntry>` from dictionary lookup across default
  and local dictionaries. There is no Python OCR process or `entry_change`
  IPC in the Tauri flow.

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
- Local dictionary files remain compatible with the existing camelCase JSON
  format; loaded raw entries are preserved and reprocessed on each change.
  Corrupt files are skipped individually, so valid dictionaries and the
  default CEDICT still load.
- Dictionary mutations update in-memory indexes and persistence together:
  failed file writes leave the previous snapshot in place. Entry create/update
  report duplicate or invalid/missing cases through their result status;
  dictionary update/delete and entry delete return command errors when the
  target id does not exist.
- Tokenizer construction is lazy and runs off the Tauri runtime. Dictionary
  headwords are preferred over conflicting embedded jieba phrases; removing a
  word rebuilds the tokenizer on the next OCR segmentation.
- A single process owns dictionary data and search; no separate runtime is
  needed and the CEDICT corpus and derived maps stay out of the webview.
