# Testing and validation

This page covers testing rules and the verification procedures that automation
does not. Validation gates, commands, and CI definitions live in `package.json`
and `.github/workflows/main.yml`; this page does not duplicate them.

## Testing rules for AI

These rules are vendored unmodified from
[goldbergyoni/golden-testing-rules-for-ai](https://github.com/goldbergyoni/golden-testing-rules-for-ai)
at pinned commit `c47c8d051fb65d67e83e09f61c7e28d25cb587fa` (MIT License,
Copyright (c) 2024 Yoni Goldberg; see
[LICENSE-golden-testing-rules.md](./LICENSE-golden-testing-rules.md)). Follow
them whenever you write or review tests:

- **Unit, integration, component, API, and service tests** (including our
  Vitest tests with mocked Tauri commands/events and Rust service tests):
  [golden-testing-rules.md](./golden-testing-rules.md). When you find a
  violation, cite the violated rule number.
- **System-wide end-to-end tests** that span multiple processes and do not
  mock the backend: [e2e-testing-best-practices.md](./e2e-testing-best-practices.md).
  Do not apply the E2E rules to unit/component tests with mocked backends.

The vendored files are not repo-specific; they apply on top of the repo's
testing setup. The only intentional formatting additions are the attribution
headers.

## Manual Tauri native OCR verification

Real desktop smoke (Windows, isolated dev data):

- Provision and start the app per [development.md](../development.md#setup)
  (`pnpm setup:rust` if needed, then `pnpm dev`).
- Trigger OCR on a safe Chinese sample (for example the checked-in safe
  Chinese OCR fixture or pasted/dropped safe Chinese text) and confirm the
  translation tab shows recognized lines, dictionary words with definitions,
  and status `available`. The first OCR request builds the dictionary-aware
  tokenizer in the background; results appear once it completes.
- Add a local dictionary entry matching a word in the sample (for example
  `你好世界` with definition `hello world`), rerun OCR on that text, and
  confirm the segmented word is kept together and the local definition/source
  appears in the translation tab. Update or delete the entry and confirm the
  next OCR run reflects the change.
- Confirm the running app has no external OCR process (only the app and
  WebView2 runtime processes), test the missing-model error path by pointing
  the resources directory at missing models, record latency and binary/model
  size, and quit to confirm `cleanup_before_exit` drains in-flight OCR and
  exits cleanly.
- Verify only the isolated dev app data directory is used (see
  [architecture.md](../architecture.md#data-and-paths)); never touch
  production `%APPDATA%/fanyi`.

## Manual Tauri dictionary verification

Real desktop smoke (Windows, isolated dev data):

- Start the app with `pnpm dev`. Open the Dictionaries page and confirm
  `Default (CEDICT)` appears with 117392 words.
- Search safe Chinese, English, and pinyin terms (for example `你好`, `hello`,
  `ni hao`, `nǐ hǎo`) and confirm results render; select an entry to open the
  read-only entry view. Numeric pinyin queries such as `ni3 hao3` produce no
  results because entries are stored with tone marks. Selecting the default
  dictionary filters to it.
- Create a local dictionary with the plus button, edit its name/URL, add,
  update, and delete an entry, then select that local dictionary and confirm
  search shows only its entries. Confirm updates and deletes are reflected
  immediately in search and lookup and that the dictionary file is written as
  pretty camelCase JSON under the dev app data directory (see
  [ADR 0003](../adr/0003-dictionary-in-rust.md)). Restart the app and confirm
  the dictionary and entries reload.
- Place an existing compatible local dictionary JSON in the isolated dev
  `dictionaries` directory, restart, and confirm it loads; place a corrupt JSON
  file there as well and confirm it is skipped with a log message while the
  app and valid dictionaries still load.
- Verify only the isolated dev app data directory is used; never touch
  production `%APPDATA%/fanyi`.

## Manual logging verification

- Run the packaged app (ideally an isolated smoke variant) and confirm
  startup/trace entries reach `%LOCALAPPDATA%\fanyi\logs\fanyi.log`; dev writes
  `fanyi-dev.log` in the same directory. Relaunch to confirm the previous
  session rotates to a dated archive, and verify warnings/errors appear
  without OCR text, definitions, or screenshot bytes in the log.

## Manual package verification

Packaging and packaged-app smoke verification are in
[packaging.md](../packaging.md#verification).
