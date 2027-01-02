# Architecture

Fanyi is a Tauri 2 desktop app with a Rust core and a React 19 + TypeScript +
Vite renderer. The Rust process owns privileged work and state; the WebView
renders UI and talks to it through Tauri commands and events. Decisions are
recorded in [adr/0001-tauri-host.md](./adr/0001-tauri-host.md),
[adr/0003-dictionary-in-rust.md](./adr/0003-dictionary-in-rust.md),
[adr/0004-screenshot-handoff.md](./adr/0004-screenshot-handoff.md), and
[adr/0005-native-ocr.md](./adr/0005-native-ocr.md). Native OCR is in
[ocr.md](./ocr.md); dictionaries and segmentation are in
[dictionary.md](./dictionary.md); packaging is in [packaging.md](./packaging.md).

## Process and code layout

- `src/renderer` — React UI, TanStack Query hooks, Zustand stores,
  and the `window.api` facade in `lib/tauri-api.ts`. The facade is installed
  unconditionally before React renders; there is no runtime host switch, Node
  runtime, or injected bridge.
- `src/shared` — types, Zod schemas, and shared query hooks.
- `src/tauri` — Tauri crate (config, capabilities, icons, resources, and Cargo
  manifest); the Rust core lives under `src/tauri/src`:
  - `lib.rs`, `main.rs`: Tauri builder, plugin registration, commands,
    lifecycle/quit cleanup.
  - `paths.rs`: dev/production app data directory resolution.
  - `theme.rs`: applies the persisted theme to the main window.
  - `services/ocr.rs`: native in-process OCR service and `MnnOcrEngine`.
  - `services/dictionary/`: CEDICT parsing, local dictionary CRUD, pinyin,
    search, and tokenizer.
  - `services/translator.rs`: composes OCR + dictionary for
    `perform_ocr_with_screenshot`.
  - `services/preferences.rs`, `services/presets.rs`, `services/storage.rs`:
    JSON stores, migration, and command handlers.
  - `services/keybinds.rs`: Rust-owned global shortcut runtime.
  - `services/screenshot.rs`, `services/screenshot_handoff.rs`: xcap capture,
    source enumeration, triggers, and token handoff.
- `public` — static assets and `cedict_ts.u8`.
- `src/tauri/resources` — OCR model metadata/checksums, third-party notices,
  and license texts; downloaded model payloads live under the gitignored
  `resources/ocr/v6-small/` files.

## IPC and renderer facade

- Renderer calls use `invoke` from `@tauri-apps/api/core`; events use `listen`
  from `@tauri-apps/api/event`. The facade owns the typed `window.api`
  contract consumed by shared query hooks and feature components.
- Binary payloads never go through JSON: screenshots return raw bytes via
  `tauri::ipc::Response`, OCR sends raw PNG bytes as a `Uint8Array` invoke body
  read from `InvokeBody::Raw`, and hotkey screenshots use a short-lived
  consume-once token (see [adr/0004-screenshot-handoff.md](./adr/0004-screenshot-handoff.md)).
- Events carry JSON only (`ocr-status-changed`,
  `trigger-screenshot-with-preset`).
- Commands cover app info/links (`get_app_version`, `get_system_os`,
  `open_external_link`), preferences and presets, screenshot sources/capture
  and triggered tokens, keybind enable/disable/query, OCR status and
  `perform_ocr_with_screenshot`, and dictionary list/search/lookup/entry CRUD.
  Command arguments are validated in Rust.

## Window and lifecycle

- `tauri-plugin-single-instance` is registered before every other plugin; a
  second launch restores, shows, and focuses the existing `main` window.
- The main window (`1024x768`) uses the renderer's header strip as its title
  bar. Base config disables native decorations (keeping the undecorated shadow)
  so Windows/Linux draw custom minimize/maximize/close controls; the strip uses
  `data-tauri-drag-region` for dragging and double-click maximize. macOS
  overrides the window in `tauri.macos.conf.json` with `titleBarStyle: Overlay`
  and a hidden title so native traffic lights sit over the same strip.
- Tauri plugins: single-instance, store, opener, and global-shortcut.
- Quit cleanup runs from `RunEvent::ExitRequested` behind a once-only
  `AtomicBool` guard: it calls `api.prevent_exit()`, awaits
  `cleanup_before_exit` (currently draining the OCR service with a 3 s grace
  period), then calls `app.exit(0)`. New service shutdown work joins this seam.
- Startup failures (for example a corrupt store) are reported to stderr and
  exit without Tauri's setup panic or overwriting user data. There is no file
  logging plugin yet; service errors and lifecycle diagnostics use `eprintln!`.
- Closing the window exits the app on all platforms; macOS reopen behavior is
  not implemented (macOS packaging is deferred; see
  [packaging.md](./packaging.md)).

## Data and paths

- `identifier` is `fanyi`. Production app data is Tauri's `app_data_dir()`
  (`%APPDATA%\fanyi` on Windows). Dev uses `<data_dir>/fanyi-dev` so it never
  touches production data.
- `preferences.json` and `presets.json` use `tauri-plugin-store` and carry
  `schemaVersion: 1`. Existing unversioned JSON documents are migrated once,
  preserving unknown keys and canonicalizing stored keybinds; malformed or
  incomplete store files fail startup with a clear error and are never
  overwritten. Store formats are documented by their Rust services/tests.
- Local dictionaries live at `<app_data_dir>/dictionaries/<id>.json` as pretty
  camelCase JSON with RFC 3339 timestamps; invalid files are logged and skipped
  individually. See [dictionary.md](./dictionary.md).
- Theme changes are applied from the `set_preference` command rather than a
  file watcher: it writes the store and calls `window.set_theme`.

## Security and capabilities

- Capabilities are minimal and per-window:
  `src/tauri/capabilities/default.json` grants `core:default`,
  `core:event:default`, and the window permissions needed by the custom
  titlebar (`allow-start-dragging`, `allow-minimize`, `allow-toggle-maximize`,
  `allow-close`, `allow-internal-toggle-maximize`) only. No `shell:*`, `fs:*`,
  `store:*`, `global-shortcut:*`, or `opener:*` capability is exposed to the
  frontend.
- Privileged work stays in Rust: store writes, filesystem access, shortcuts,
  screenshots, OCR, and opening links. `open_external_link` accepts only
  absolute `http`/`https` URLs; everything else is rejected before reaching the
  OS opener.
- The frontend can call custom `#[tauri::command]` handlers, so keep the command
  surface small and validate arguments in Rust.

## Screenshots, presets, and shortcuts

- Global shortcuts are owned by Rust through `tauri-plugin-global-shortcut`.
  `services/keybinds.rs` is a generic runtime keyed by opaque binding ids and
  callbacks and knows nothing about presets or storage. Presets in
  `presets.json` are the source of truth: startup reads them and registers each
  keybind callback, and add/update/delete sync or roll back bindings with the
  store write.
- Accelerators use canonical tokens (`Control+Shift+A`, `Super+Space`, `Up`,
  literal punctuation). The renderer's `PresetEditor` captures tokens and
  `PresetKeybindDisplay` renders friendly labels; stored legacy keybind strings
  are converted during preset migration. The Rust runtime parses only
  canonical accelerators accepted by the shortcut plugin. Invalid stored
  keybinds are logged and skipped at startup without blocking launch; add and
  update reject invalid or duplicate shortcuts with a clear error. Disabling
  keybinds unregisters custom shortcuts and enabling re-registers them
  idempotently.
- On a matching shortcut, Rust captures the preset screenshot immediately with
  xcap, stores PNG bytes under a consume-once token (60 s TTL, max 16 pending),
  and emits `trigger-screenshot-with-preset` with `presetId` + `token`. The
  renderer fetches bytes with `take_triggered_screenshot`, opens a translation
  tab, and drives OCR.
- Capture uses xcap at native resolution and stores crop rectangles in native
  source pixels. Screen source ids use the stable display name
  (`screen:name:<device name>`, falling back to `screen:<native id>` when no
  name is available) so persisted presets survive Windows `HMONITOR` handle
  changes; macOS keeps its native display id. Window source ids use the
  session-scoped `window:<native window id>`. Preview captures accept only
  screenshot options, so unsaved presets need no persisted metadata. Missing
  or stale sources surface a capture error instead of a silent fallback: the
  preview error explains which source is unavailable and offers a dropdown of
  currently available sources with the closest match preselected (legacy
  display index when present, otherwise the first available source). The
  preview branches on the serialized screenshot error code, not message text.
  Applying a selection rebinds the preset source while keeping the crop
  rectangle.
- Windows keeps xcap's default GDI capture backend. Reported window dimensions
  can differ slightly from the captured PNG (a few pixels from window borders),
  and GPU-composited windows may capture only their chrome; xcap's optional
  `wgc` (Windows Graphics Capture) backend is a candidate for browser window
  presets. Screen capture is unreliable while the desktop is locked or
  inactive.
- `get_system_os` returns `std::env::consts::OS` (`windows`, `macos`, `linux`);
  the renderer checks `macos` for macOS layout.
