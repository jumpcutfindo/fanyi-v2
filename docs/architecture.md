# Architecture

Fanyi is a Tauri 2 desktop app with a Rust core and a React 19 + TypeScript +
Vite renderer. The Rust process owns privileged work and state; the WebView
renders UI and talks to it through Tauri commands and events. Decisions are
recorded in [ADR 0001](./adr/0001-tauri-host.md),
[ADR 0003](./adr/0003-dictionary-in-rust.md),
[ADR 0004](./adr/0004-screenshot-handoff.md), and
[ADR 0005](./adr/0005-native-ocr.md). Setup and conventions are in
[development.md](./development.md); topic notes are in [ocr.md](./ocr.md) and
[dictionary.md](./dictionary.md); packaging is in [packaging.md](./packaging.md);
manual verification is in [testing/README.md](./testing/README.md).

## Process and IPC boundaries

- The renderer talks to Rust only through the typed `window.api` facade in
  `src/renderer/lib/tauri-api.ts`, installed unconditionally before React
  renders. There is no runtime host switch, Node runtime, or injected bridge.
- Privileged work stays in Rust: store writes, filesystem access, shortcuts,
  screenshots, OCR, dictionaries, and opening external links. Keep the command
  surface small and validate arguments in Rust.
- Binary payloads (screenshots, OCR input) cross IPC as raw bytes, never
  base64; events carry JSON only. Hotkey screenshot handoff follows the token
  protocol in [ADR 0004](./adr/0004-screenshot-handoff.md).

## Window and lifecycle

- A second launch restores, shows, and focuses the existing `main` window.
  `tauri-plugin-single-instance` must stay registered before every other plugin
  for that to work.
- The renderer's header strip is the window title bar. Base config disables
  native decorations so Windows/Linux draw custom window controls; the macOS
  config override keeps native traffic lights over the same strip
  (`src/tauri/tauri.macos.conf.json`).
- Quit cleanup runs from `RunEvent::ExitRequested` behind a once-only guard:
  it prevents the immediate exit, awaits `cleanup_before_exit` (currently
  draining the OCR service), then exits. New service shutdown work joins this
  seam.
- `tauri-plugin-log` writes logs to stdout and a rotating file under the
  platform log directory (`%LOCALAPPDATA%\fanyi\logs` on Windows); dev uses
  `fanyi-dev.log` there so it never modifies production logs. Rotation and
  level configuration live in `src/tauri/src/lib.rs`. Service diagnostics use
  the `log` macros, with `trace` for notable actions.
- Startup failures (for example a corrupt store) are logged and also echoed to
  stderr before exit, without Tauri's setup panic or overwriting user data.
- Closing the window exits the app on all platforms; macOS reopen behavior is
  not implemented (macOS packaging is deferred; see
  [packaging.md](./packaging.md)).

## Data and paths

- Production app data is Tauri's `app_data_dir()` (`%APPDATA%\fanyi` on
  Windows). Dev runs use `<data_dir>/fanyi-dev` so they never touch production
  data; use the isolated dev directory for development and smoke tests.
- `preferences.json` and `presets.json` are versioned against
  `schemaVersion`; unversioned documents migrate once while preserving unknown
  keys and canonicalizing stored keybinds. Malformed or incomplete store files
  fail startup with a clear error and are never overwritten. Exact store
  schemas live in the Rust services and their tests.
- Local dictionaries live under the app data directory; invalid files are
  logged and skipped individually (see [dictionary.md](./dictionary.md)).
- Theme changes are applied from the `set_preference` command rather than a
  file watcher: it writes the store and updates the window theme.

## Security and capabilities

- Capabilities are minimal and per-window: `src/tauri/capabilities/default.json`
  grants only the core window and event permissions needed by the custom
  titlebar. No `shell:*`, `fs:*`, `store:*`, `global-shortcut:*`, or `opener:*`
  capability is exposed to the frontend.
- `open_external_link` accepts only absolute `http`/`https` URLs; everything
  else is rejected before reaching the OS opener.
- The frontend can call custom `#[tauri::command]` handlers, so keep the
  command surface small and validate arguments in Rust.

## Screenshots, presets, and shortcuts

- Global shortcuts are owned by Rust through `tauri-plugin-global-shortcut`.
  `presets.json` is the source of truth: startup registers stored keybind
  callbacks, and add/update/delete sync or roll back bindings with the store
  write. On a matching shortcut, Rust captures the preset screenshot
  immediately and hands it to the renderer using
  [ADR 0004](./adr/0004-screenshot-handoff.md).
- Stored accelerators use canonical tokens; legacy keybind strings are
  converted during preset migration. Invalid stored keybinds are logged and
  skipped at startup without blocking launch; add and update reject invalid or
  duplicate shortcuts.
- Screen source ids use stable display names on Windows/Linux so persisted
  presets survive changing `HMONITOR`/XRandR ids; macOS keeps its native
  display id. Window source ids are session-scoped. Missing or stale sources
  surface a capture error and a source picker instead of a silent fallback;
  the preview UI branches on the serialized screenshot error code, not message
  text.
- Windows keeps xcap's default GDI capture backend. Reported window dimensions
  can differ slightly from the captured PNG (a few pixels from window borders),
  and GPU-composited windows may capture only their chrome; xcap's optional
  `wgc` (Windows Graphics Capture) backend is a candidate for browser window
  presets. Screen capture is unreliable while the desktop is locked or
  inactive.
