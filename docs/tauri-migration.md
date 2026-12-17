# Tauri migration (Stage 2)

Stage 2 is a strangler migration from Electron to Tauri 2 while keeping the
React 19 renderer and the Python OCR sidecar. **S2-1 scaffold landed; Electron
remains the shippable host** until the cutover slice. Decisions are recorded in
[adr/0001-tauri-host.md](./adr/0001-tauri-host.md).

## Current scaffold (S2-1)

- `apps/fanyi/src-tauri/` contains `Cargo.toml` (package `fanyi`, lib
  `fanyi_lib`, `tauri 2`, `serde`, `serde_json`), `build.rs`, `src/main.rs`,
  `src/lib.rs`, `tauri.conf.json`, `capabilities/default.json`, icons,
  `binaries/.gitkeep`, `Cargo.lock`, and `scripts/copy-sidecar.mjs`.
- `tauri.conf.json` uses identifier `fanyi`, product name `Fanyi`, window label
  `main` at 1024×768, dev URL `http://localhost:1420` (`beforeDevCommand:
  pnpm dev:tauri`, `beforeBuildCommand: pnpm build:tauri`, `frontendDist:
  ../dist`), NSIS target, and **CSP is `null`**. The window keeps **native
  window decorations**.
- `vite.tauri.config.ts` is renderer-only: it drops `vite-plugin-electron`,
  the preload build, and Node polyfills; keeps the `@main`/`@renderer`/
  `@shared` aliases plus a temporary `buffer` alias (S2-5 replaces renderer
  `Buffer` with `ArrayBuffer`); uses port 1420 with `strictPort`; ignores
  `src-tauri` in watch; builds to `dist`. `vite.config.ts` stays untouched for
  Electron.
- `src/renderer/lib/tauri-api.ts` detects Tauri via `__TAURI_INTERNALS__` and
  installs a Tauri-backed `window.api` facade before React renders. Implemented
  commands: `get_app_version`, `get_system_os`, `get_preferences` (defaults
  only), `set_preference` (logs, does not persist), `get_screenshot_presets`
  (empty), `get_ocr_status` (stub status plus a one-shot `ocr-status-changed`
  event after 1.5 s). Every other method rejects with
  `<method> is not ported to Tauri yet`; array-returning methods
  (`getScreenshotSources`, `getUsedKeybinds`, `getDictionaries`) return `[]`.
  The scaffold does not port preferences, presets, screenshots, dictionaries,
  keybinds, or OCR yet.
- `src-tauri/scripts/copy-sidecar.mjs` copies `apps/python-ocr/dist/fanyi_ocr`
  to `src-tauri/binaries/fanyi_ocr-<host triple>[.exe]`. It is a build helper
  only: `tauri.conf.json` does **not** declare `externalBin` yet (S2-9).
- Capability `default.json` for `main` currently grants `core:default` and
  `core:event:default`.
- Dependencies: `@tauri-apps/api` and `@tauri-apps/cli` `^2.13.0`.
- `pnpm check:rust` runs `cargo fmt --check`, `cargo clippy --all-targets -- -D
  warnings`, and `cargo test`; the separate CI `rust` job pins toolchain
  `1.100.1` with Linux Tauri system libraries (see
  [testing/README.md](./testing/README.md)).
- macOS packaging and lifecycle parity are deferred; Stage 2 targets Windows
  first (macOS dock/activate parity is an explicit open item).

## Service mapping

| Electron (current) | Tauri 2 target | Notes |
| --- | --- | --- |
| `BrowserWindow` | `WebviewWindow` / `app.windows` | native decorations first; custom titlebar later |
| `app.whenReady()` | `tauri::Builder::setup` | window from config |
| single-instance lock | `tauri-plugin-single-instance` | register first; restore and focus |
| `before-quit` | `RunEvent::ExitRequested` + `prevent_exit()` | async OCR cleanup, then `app.exit(0)` |
| `ipcMain.handle` | `#[tauri::command]` + `generate_handler!` | keep command names close to channels |
| `webContents.send` | `Emitter::emit` / `emit_to` | JSON only; binary via tokens + raw `Response` |
| preload `window.api` | TS facade calling `invoke`/`listen` | keep `window.api` shape |
| `desktopCapturer` | `xcap` crate | resize to 2560×1440 before crops |
| `globalShortcut` | `tauri-plugin-global-shortcut` | register in Rust; normalize keybinds |
| `electron-store` | `tauri-plugin-store` | async JSON; dev/prod data isolation |
| `electron-log/main` | `tauri-plugin-log` + `log` | keep `app`/`ocr` scopes |
| `app.getPath('userData')` | `app.path().app_data_dir()` | identifier `fanyi` matches Electron userData |
| `process.resourcesPath` | `app.path().resource_dir()` | CEDICT resource |
| `shell.openExternal` | `tauri-plugin-opener` | allow http/https |
| `fuse.js` | Rust matcher (e.g. `fuzzy-matcher`/`nucleo-matcher`) | behavior differs; parity fixtures needed |
| `pinyin-pro` | `pinyin` crate | verify `numToSymbol` parity |
| `zod` schemas | `serde` structs + validation | typed command errors |

Dictionaries move to Rust rather than a Node sidecar or the renderer; see
[adr/0003-dictionary-in-rust.md](./adr/0003-dictionary-in-rust.md). OCR
transport moves to stdin/stdout with a sentinel and loopback-TCP fallback; see
[adr/0002-ocr-transport.md](./adr/0002-ocr-transport.md).

## Conventions for future slices

- Rust slices follow [rust/README.md](./rust/README.md) and the vendored
  BeautifulRust skills (`rust-best-practices`, `rust-review`, `rust-port`).
- Add Rust modules under `apps/fanyi/src-tauri/src/` by feature (for example
  `commands/`, `services/`), keep Tauri command names global and explicit, and
  register them in one `generate_handler!` call.
- Keep privileged work (spawn, filesystem, shortcuts, store writes) in Rust; do
  not add `shell:*`, `fs:*`, `store:*`, or `global-shortcut:*` capability
  permissions to the frontend.
- Events are JSON-only. Return binary payloads (screenshots) via raw
  `tauri::ipc::Response` / request body or short-lived token handoff, never
  event payloads or base64.
- Keys and identifiers must keep compatibility with Electron data:
  `identifier: "fanyi"`, `preferences.json`/`presets.json` migration with
  `schemaVersion`, and local dictionaries under
  `<app_data_dir>/dictionaries`. Dev must not touch production data.
- Capabilities are minimal and per-window; validate all command arguments in
  Rust. CSP is `null` in the scaffold and must be tightened when the frontend
  security work lands.
- Renderer-only changes go through `vite.tauri.config.ts` and the facade in
  `src/renderer/lib/tauri-api.ts`; leave `vite.config.ts`/preload intact until
  cutover.
- Every Rust slice must pass `pnpm check:rust`; keep `Cargo.lock` committed and
  keep CI's `rust` job green. Note that adding `externalBin` will require
  deciding how CI provides or stubs the sidecar binary.
- Packaging (NSIS, resources, `externalBin`) stays manual-verify in S2-9; see
  [packaging.md](./packaging.md).
