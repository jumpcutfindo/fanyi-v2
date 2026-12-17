# Dictionaries

## Default CEDICT dictionary

`src/main/services/dictionary.ts` initializes the default dictionary from
`cedict_ts.u8` in the public resource directory (`process.env.VITE_PUBLIC` in
dev, resources root in packaged builds — see [packaging.md](./packaging.md)).
In the Python sidecar it is read from `OCR_PUBLIC_PATH`/`PUBLIC_PATH`. Parsing
uses the line regex for `traditional simplified [pinyin] /definitions/`,
lowercases pinyin, and ignores lines that do not match. The default dictionary
is named `Default (CEDICT)`, has id `default` and type `system`.

`rawEntriesToMap` builds the per-dictionary `wordMap`:

- Skips entries whose definitions include `variant of`.
- Converts entry pinyin and bracketed pinyin in definitions to tone marks via
  `pinyin-pro`'s `convert(..., { format: 'numToSymbol' })`.
- Splits definitions on `/`, extracts Chinese-word links with their start
  offsets, tags each definition with its source dictionary name and type, and
  merges duplicate simplified entries by appending definitions.

Lookups (`getDictionaryEntries`) return matching entries from the default and
local dictionaries combined, and if a queried word has no entry, split it into
individual characters and look each up.

## Search

`searchDictionaries` uses Fuse.js over the raw entries of the selected
dictionaries (all, or one specific dictionary id) with threshold `0.2`,
distance `600`, `ignoreDiacritics: true`, equal weights on `traditional`,
`simplified`, `pinyin`, and `definitions`, and `offset`/`limit` slicing. An
empty query returns all entries sliced. Results are passed back through
`getDictionaryEntries` to build linked entries.

## Local JSON dictionaries

Local dictionaries are stored as one JSON file per dictionary at
`<userData>/dictionaries/<id>.json` — `LOCAL_DICTIONARIES_DIR` is
`${app.getPath('userData')}/dictionaries`; dev runs use `fanyi-dev` (see
[architecture.md](./architecture.md)). At startup `initLocalDictionaries`
creates the folder if missing and loads each file.

Validation uses `customDictionarySchema` in `src/shared/types/dictionary.ts`
(zod): `id`, `name`, `rawEntries` (each `id`, `simplified`, `traditional`,
`pinyin`, `definitions` as strings), optional `url`, and coerced date
`createdOn`/`modifiedOn`. Invalid files are logged and skipped on load; saves
parse before writing (`saveLocalDictionary`). CRUD (`createDictionary`,
`updateDictionary`, `deleteDictionary` and entry variants) generates UUIDs,
updates timestamps, rebuilds `wordMap`, and persists JSON with 2-space indent.
Entry create/update enforce uniqueness of `simplified` within a dictionary and
return `{ status: 'success' | 'duplicate' | 'error' }`.

## Sync with OCR

The Python process loads CEDICT and local user dictionaries into its jieba word
list. Dictionary mutations that change lookup words must notify it via
`sendCommand({ action: 'entry_change', ... })`:

- Add entry → `type: 'add'`.
- Delete entry → `type: 'remove'`.
- Rename an entry → `remove` old word then `add` new word.

Python updates word counts and only reloads jieba when the word set actually
changes. See [ocr.md](./ocr.md) for the sidecar protocol.
