# Tauri migration (Stage 2)

Stage 2 is a strangler migration from Electron to Tauri 2 while keeping the
React renderer and the Python OCR sidecar. Electron remains the shippable host
until the cutover slice. Decisions are recorded in
[adr/0001-tauri-host.md](./adr/0001-tauri-host.md); the dictionary engine is in
[adr/0003-dictionary-in-rust.md](./adr/0003-dictionary-in-rust.md), the
hotkey screenshot handoff is in
[adr/0004-screenshot-handoff.md](./adr/0004-screenshot-handoff.md), and native
in-process OCR is in [adr/0005-native-ocr.md](./adr/0005-native-ocr.md).
[adr/0002-ocr-transport.md](./adr/0002-ocr-transport.md) is superseded for
Tauri; Electron keeps its Python sidecar until S2-10.

## Conventions for future slices

- Rust slices follow [rust/README.md](./rust/README.md) and the vendored
  BeautifulRust skills (`rust-best-practices`, `rust-review`, `rust-port`).
- Keep privileged work (spawn, filesystem, shortcuts, store writes, external
  links) in Rust; do not add `shell:*`, `fs:*`, `store:*`,
  `global-shortcut:*`, or `opener:*` capability permissions to the frontend.
  Keep capabilities minimal and per-window, and validate command arguments in
  Rust (for example, `open_external_link` accepts only `http`/`https` URLs).
- Register `tauri-plugin-single-instance` before every other plugin. Quit
  cleanup runs from `RunEvent::ExitRequested` behind a once-only guard
  (`prevent_exit`, await `cleanup_before_exit`, then `app.exit(0)`); join new
  service shutdown work in that seam instead of adding per-service exit hooks.
- Events are JSON-only. Return binary payloads (screenshots) via raw
  `tauri::ipc::Response` / request body or short-lived token handoff, never
  event payloads or base64. See
  [adr/0004-screenshot-handoff.md](./adr/0004-screenshot-handoff.md) for the
  hotkey screenshot handoff rationale.
- Global shortcuts are Rust-owned through `tauri-plugin-global-shortcut` (no
  `global-shortcut:*` capability). `services/keybinds.rs` is a generic runtime
  keyed by opaque binding ids and callbacks; it knows nothing about presets or
  storage. Presets remain the source of truth in `presets.json` and compose the
  runtime: startup reads presets and registers each keybind callback, and
  add/update/delete sync or roll back those bindings with the store write.
  The renderer owns keybind formatting: `PresetEditor` captures canonical
  accelerator tokens (`Control+Shift+A`, `Super+Space`, `Up`, literal
  punctuation) and `PresetKeybindDisplay` maps them to friendly UI labels.
  One-time presets migration converts legacy renderer strings (`Ctrl + Shift +
  A`, `Meta + Space`) to that canonical format; the Rust runtime only parses
  canonical accelerators through the plugin, with no key-name or modifier alias
  table. Only plugin-supported keys are accepted, so combinations using `+` as
  the main key or Electron-only accelerator aliases fail validation. Preset
  shortcut triggers capture with xcap, store PNG bytes under a consume-once
  token (60 s TTL, up to 16 pending), and emit
  `trigger-screenshot-with-preset` with `presetId` + `token`; the renderer
  fetches bytes via `take_triggered_screenshot`. Invalid stored keybinds are
  logged and skipped at startup without blocking launch (only active bindings
  appear in `get_used_keybinds`); add and update reject invalid or duplicate
  shortcuts with a clear error. Disabling keybinds (while editing a preset)
  unregisters custom shortcuts and enabling re-registers them idempotently.
- Keep compatibility with Electron data and identifiers (`fanyi`,
  `preferences.json`/`presets.json` with `schemaVersion`, and local
  dictionaries under `<app_data_dir>/dictionaries`). Store migration is
  one-time and idempotent; malformed or incomplete store files fail startup
  with a clear error and are never overwritten. Dev uses
  `<data_dir>/fanyi-dev` (via `tauri::is_dev()`) and must not touch production
  data.
- Renderer-only changes for the Tauri host go through `vite.tauri.config.ts`
  and the facade in `src/renderer/lib/tauri-api.ts`; leave the Electron Vite
  config and preload intact until cutover.
- OCR in Tauri is native and in-process (`services/ocr.rs`, `ocr-rs` 2.4.1 +
  static MNN, PP-OCRv6 small models provisioned into
  `src-tauri/resources/ocr/v6-small` with tracked checksums and
  `resources/THIRD-PARTY-NOTICES.md` + `resources/licenses/`, gitignored model
  payloads, and only runtime model/notice/license files bundled).
  There is no OCR sidecar, `tauri-plugin-shell`, `externalBin`, temp PNG,
  process-tree kill, or idle shutdown. Dev reads models from the manifest
  `resources` directory; production reads them from `resource_dir()` under
  `ocr/v6-small`. Status flows through `get_ocr_status` and
  `ocr-status-changed` (`startup`/`available`/`unavailable`/`shutdown`);
  `services/translator.rs` composes OCR with the dictionary service without
  coupling them: `TranslatorService` owns `recognize_and_translate`, and
  `perform_ocr_with_screenshot` takes raw PNG bytes as the invoke body and
  returns `OcrResponse` whose `ocrResult.segmented_text` comes from the
  dictionary-aware `jieba-rs` tokenizer and whose `translations` are typed
  `DictionaryEntry` values from default and local dictionary lookup. See
  [adr/0005-native-ocr.md](./adr/0005-native-ocr.md).
- Dictionary core in `services/dictionary/` (S2-7/S2-8): lazy, thread-safe,
  background-started CEDICT load from `../public/cedict_ts.u8` in dev or
  `resource_dir()/cedict_ts.u8` in production (bundled via `tauri.conf.json`);
  missing/corrupt CEDICT files return clear errors. Local dictionaries load
  from `<app_data_dir>/dictionaries/*.json` (dev uses `fanyi-dev`); invalid
  files are logged and skipped, and local CRUD persists pretty camelCase JSON
  with RFC 3339 timestamps. Pinyin conversion uses `pinyin_pro` 3.29.4, search
  uses `frizbee` Smith-Waterman fuzzy matching over normalized traditional,
  simplified, pinyin, and definition fields, and segmentation uses
  `jieba-rs` 0.12.1 (MIT) with embedded jieba words plus dictionary headwords.
  Runtime third-party notices and license texts are listed in
  [packaging.md](./packaging.md) and shipped under `resources/`.
  Behavior is recorded in [adr/0003-dictionary-in-rust.md](./adr/0003-dictionary-in-rust.md)
  (`space: "specific"` with `dictionaryId: "default"` searches the default
  dictionary, local ids search only that local dictionary, unknown ids return
  `[]`, and numeric pinyin queries such as `ni3 hao3` do not match converted
  pinyin). The facade revives dictionary dates to `Date` for list, create, and
  update responses; all dictionary and entry CRUD commands are wired.
- Windows packaging: `tauri.conf.json` builds an NSIS `currentUser` installer
  with the Fanyi icon, only runtime resources (CEDICT, OCR models, root
  `THIRD-PARTY-NOTICES.md` + `licenses/`), and WebView2
  `downloadBootstrapper`; uninstall preserves `%APPDATA%/fanyi` unless the
  user explicitly opts in to deleting app data. See
  [packaging.md](./packaging.md) for build/verify steps and sizes; macOS
  signing/notarization/TCC/DMG remain deferred.
- Native OCR build inputs and model payloads are provisioned outside Cargo by
  `scripts/provision-rust.mjs` (pinned MNN prebuilt + libclang + PP-OCRv6
  small models, verified by SHA-256; native tools cache under
  `apps/fanyi/src-tauri/.rust-deps`, models under the gitignored OCR resources
  directory). `.cargo/config.toml` wires
  `MNN_LIB_DIR`, `MNN_INCLUDE_DIR`, and `LIBCLANG_PATH`, and Windows builds
  use the static CRT to match MNN. Build prerequisites are in
  [development.md](./development.md).
- Every Rust slice must pass `pnpm check:rust`; keep `Cargo.lock` committed and
  the Rust CI jobs (Linux and Windows) green. `pnpm check:rust` runs the
  provisioning script before fmt/clippy/test.
- Screenshot captures stay at xcap's native resolution and store crop rectangles
  in native source pixels. Screen source ids use the stable display name
  (`screen:name:<device name>`, falling back to `screen:<native id>` when no
  name is available) so persisted presets survive Windows `HMONITOR` handle
  changes; macOS keeps its native display id. Window source ids use the
  session-scoped `window:<native window id>`. Preview captures accept only
  screenshot options, so unsaved presets do not need persisted metadata.
  Missing or stale sources surface a capture error with retry/edit guidance
  instead of a silent fallback. Old Electron source ids and 2560x1440 crop
  coordinates are intentionally not migrated, so those presets must be
  re-pointed and re-cropped if used. xcap's Linux build dependencies are
  listed in the Rust CI job.
- Windows keeps xcap's default GDI capture backend. Reported window dimensions
  can differ slightly from the captured PNG (a few pixels from window borders),
  and GPU-composited windows may capture only their chrome; xcap's optional
  `wgc` (Windows Graphics Capture) backend is the candidate to revisit for
  browser/Electron window presets.
- Screen capture is unreliable while the desktop is locked or inactive.
