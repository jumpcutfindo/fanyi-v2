# Tauri migration (Stage 2)

Stage 2 is a strangler migration from Electron to Tauri 2 while keeping the
React renderer and the Python OCR sidecar. Electron remains the shippable host
until the cutover slice. Decisions are recorded in
[adr/0001-tauri-host.md](./adr/0001-tauri-host.md); the planned OCR transport
and dictionary port are in [adr/0002-ocr-transport.md](./adr/0002-ocr-transport.md)
and [adr/0003-dictionary-in-rust.md](./adr/0003-dictionary-in-rust.md), and the
hotkey screenshot handoff is in
[adr/0004-screenshot-handoff.md](./adr/0004-screenshot-handoff.md).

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
- Every Rust slice must pass `pnpm check:rust`; keep `Cargo.lock` committed and
  the Rust CI job green. Adding `externalBin` will require deciding how CI
  provides or stubs the sidecar binary.
- Screenshot captures stay at xcap's native resolution and store crop rectangles
  in native source pixels. Source ids are xcap-native (`screen:<monitor id>`
  and `window:<native window id>`) and resolve against the current xcap source
  list; a missing source is an error with no fallback. Old Electron source ids
  and 2560x1440 crop coordinates are intentionally not migrated, so those
  presets must be re-pointed and re-cropped if used. xcap's Linux build
  dependencies are listed in the Rust CI job.
- Windows keeps xcap's default GDI capture backend. Reported window dimensions
  can differ slightly from the captured PNG (a few pixels from window borders),
  and GPU-composited windows may capture only their chrome; xcap's optional
  `wgc` (Windows Graphics Capture) backend is the candidate to revisit for
  browser/Electron window presets.
- Screen capture is unreliable while the desktop is locked or inactive.
- OCR uses the Python sidecar over newline-delimited JSON on stdin/stdout:
  commands on stdin, `@fanyi:<json>` sentinel lines on stdout (non-sentinel
  output is ignored as native noise), and JSON logs on stderr. `model_ready`
  carries protocol version 2; hosts reject missing/other versions and exits
  before the handshake with a clear rebuild hint. Electron's main-process OCR
  service and the Rust supervisor speak the same protocol until cutover.
  `services/ocr.rs` owns the lifecycle via `tauri-plugin-shell` (Rust use only,
  no `shell:*` capability): 2 s deferred warm-up, lazy restart on demand,
  serialized requests, 30 s request timeout, 15 min idle shutdown, and a 3 s
  graceful stdin `exit` before killing the process group/job. Status changes
  are emitted as `ocr-status-changed`; `get_ocr_status` reports real status.
  `perform_ocr_with_screenshot` accepts a raw PNG invoke body (never base64),
  writes `<temp>/fanyi/ocr-image-<uuid>.png` and removes it on every path.
  Dictionary translations are intentionally returned as an empty array until
  S2-7/S2-8 (not faked). Dev smoke runs the built
  `apps/python-ocr/dist/fanyi_ocr(.exe)`; packaged `externalBin`/resource
  resolution is deferred to S2-9, and `USER_DATA_PATH` stays isolated under
  `fanyi-dev` in dev.
