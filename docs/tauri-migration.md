# Tauri migration (Stage 2)

Stage 2 is a strangler migration from Electron to Tauri 2 while keeping the
React renderer and the Python OCR sidecar. Electron remains the shippable host
until the cutover slice. Decisions are recorded in
[adr/0001-tauri-host.md](./adr/0001-tauri-host.md); the planned OCR transport
and dictionary port are in [adr/0002-ocr-transport.md](./adr/0002-ocr-transport.md)
and [adr/0003-dictionary-in-rust.md](./adr/0003-dictionary-in-rust.md).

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
  event payloads or base64.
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
- Every Rust slice must pass `pnpm check:rust`; keep `Cargo.lock` committed and
  the Rust CI job green. Adding `externalBin` will require deciding how CI
  provides or stubs the sidecar binary.
- Screenshot captures are normalized to Electron's 2560x1440 fit box
  (preserving aspect ratio, upscaling smaller sources) before stored crop
  rectangles are applied. Source ids keep Electron's forms:
  `screen:<index>:<suffix>` resolves against the primary-first monitor list and
  falls back to the primary monitor when the index is unavailable;
  `window:<native-handle>:<suffix>` resolves by handle and a missing window is
  an error rather than another capture. xcap's Linux build dependencies are
  listed in the Rust CI job.
- Windows keeps xcap's default GDI capture backend. The optional `wgc` (Windows
  Graphics Capture) feature was evaluated and captured GDI windows with exact
  source dimensions, but it did not capture GPU-composited Electron window
  content in the locked test session; revisit `wgc` on an unlocked Windows
  desktop before relying on browser/Electron window captures. GDI screen
  capture is also unreliable on locked or inactive desktops.
