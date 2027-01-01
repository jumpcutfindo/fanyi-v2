# Testing and validation

This page covers testing rules and the verification procedures that automation
does not. Validation gates, commands, and CI definitions live in `package.json`,
the app package manifests, and `.github/workflows/main.yml`; this page does not
duplicate them.

## Testing rules for AI

These rules are vendored unmodified from
[goldbergyoni/golden-testing-rules-for-ai](https://github.com/goldbergyoni/golden-testing-rules-for-ai)
at pinned commit `c47c8d051fb65d67e83e09f61c7e28d25cb587fa` (MIT License,
Copyright (c) 2024 Yoni Goldberg; see
[LICENSE-golden-testing-rules.md](./LICENSE-golden-testing-rules.md)). Follow
them whenever you write or review tests:

- **Unit, integration, component, API, and service tests** (including our
  Vitest and pytest tests with mocked Electron/Python collaborators):
  [golden-testing-rules.md](./golden-testing-rules.md). When you find a
  violation, cite the violated rule number.
- **System-wide end-to-end tests** that span multiple processes and do not
  mock the backend: [e2e-testing-best-practices.md](./e2e-testing-best-practices.md).
  Do not apply the E2E rules to unit/component tests with mocked backends.

The vendored files are not repo-specific; they apply on top of the repo's
testing setup. The only intentional formatting additions are the attribution
headers.

## Manual Tauri native OCR verification

Automated Rust tests cover fixture OCR, result mapping, fake-engine lifecycle
behavior, and dictionary-backed `segmented_text`/translations. For a real
desktop smoke (Windows, isolated dev data):

- Run `pnpm setup:rust` once (or let `pnpm check:rust` provision). Start the
  Tauri host with `pnpm --filter fanyi tauri dev`; dev OCR models are
  provisioned from pinned commit/checksums into
  `apps/fanyi/src-tauri/resources/ocr/v6-small`.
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
- Confirm Tauri spawns no `fanyi_ocr`/Python child process, test the
  missing-model error path by pointing the resources directory at missing
  models, record latency and binary/model size, and quit to confirm
  `cleanup_before_exit` drains in-flight OCR and exits cleanly.
- Verify only the isolated `fanyi-dev` app data directory is used; never touch
  production `%APPDATA%/fanyi`.

## Manual Tauri dictionary verification

Automated Rust tests cover CEDICT parsing, local JSON loading/validation,
CRUD persistence, pinyin/definition conversion, links, lookup fallback,
expected search results, OCR segmentation/translations, and error paths;
Vitest covers the renderer facade. For a real desktop smoke (Windows,
isolated dev data):

- Start the Tauri host with `pnpm --filter fanyi tauri dev` (dev reads
  `apps/fanyi/public/cedict_ts.u8`; production resolves the bundled
  `resource_dir()/cedict_ts.u8`). Open the Dictionaries page and confirm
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
  pretty camelCase JSON at `<app_data_dir>/dictionaries/<id>.json` (dev:
  `fanyi-dev`). Restart the app and confirm the dictionary and entries reload.
- Place an existing compatible local dictionary JSON in the isolated
  `fanyi-dev/dictionaries` directory, restart, and confirm it loads; place a
  corrupt JSON file there as well and confirm it is skipped with a log message
  while the app and valid dictionaries still load.
- Confirm Tauri spawns no `fanyi_ocr`/Python child process and only the
  isolated `fanyi-dev` data directory is used; never touch production
  `%APPDATA%/fanyi`.

## Manual package verification

The automated gate does not exercise packaging or a packaged real OCR run.
Verify manually when changing packaging, shipped resources, the installer, or
the OCR sidecar; see [packaging.md](../packaging.md) for the resource layout,
NSIS behavior, sizes, and notices.

Tauri Windows NSIS:

- Run `pnpm setup:rust` once, then `pnpm --filter fanyi tauri build`; confirm
  the installer is produced at
  `apps/fanyi/src-tauri/target/release/bundle/nsis/Fanyi_<version>_x64-setup.exe`.
  `7z l <installer>` should list `fanyi.exe`, `cedict_ts.u8`,
  `THIRD-PARTY-NOTICES.md`, `licenses/*`, `ocr/v6-small/*`, and
  `uninstall.exe`, with no README/SHA256SUMS, `fanyi_ocr`, Python runtime, or
  sidecar payloads.
- To smoke-test the packaged app without touching production `%APPDATA%/fanyi`
  or an existing Fanyi install, build a temporary variant with `--config`
  overriding `productName` and `identifier` (for example `Fanyi Smoke` and
  `fanyi-s2-9-smoke`), install silently with `/S`, and launch it. Confirm the
  Dictionaries page shows `Default (CEDICT)` with `117392 words`, search `你好`
  returns `hello; hi`, OCR on the safe Chinese fixture returns words and
  dictionary translations, and local dictionaries write under the smoke data
  directory. Confirm no `fanyi_ocr`/Python process appears and production
  `%APPDATA%/fanyi` is unchanged. Uninstall the smoke build and confirm its
  data directory is preserved by default; the uninstaller only deletes app
  data when "Delete the application data" or `/DELETEAPPDATA` is chosen.
- Do not install the real package over an existing production Fanyi install
  unless you are intentionally validating the cutover. Use the installer's
  default `currentUser` path `%LOCALAPPDATA%\Fanyi` and back up
  `%APPDATA%\fanyi` before destructive uninstall checks.

Electron:

- `pnpm build:ocr && pnpm build:fanyi` produces the Electron installer (see
  `apps/fanyi/electron-builder.json5`).
- Install and launch the packaged app; confirm CEDICT loads from resources
  outside `app.asar` and the OCR executable starts from resources.
- Run an OCR request against a real screenshot and confirm dictionary lookup
  works.
- Quit the app and confirm no `fanyi_ocr` process or `_MEI*` temp folder remains
  (see the OCR service in `apps/fanyi/src/main/services/ocr.ts` and
  `apps/python-ocr/app/utils.py`).
