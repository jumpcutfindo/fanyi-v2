# ADR 0001: Tauri 2 as the desktop host

Status: Accepted; implemented. Tauri 2 is the only app host.

## Context

Fanyi is a desktop reading app built on React 19 + Vite. Bundling a full
browser and Node runtime would add a large runtime and a second language for
privileged services. Tauri 2 pairs the OS WebView with a Rust core, keeping one
native process for filesystem, shortcuts, capture, OCR, and dictionary work.

## Decision

- Keep the React 19 renderer, TanStack Query, Zustand, and existing UI code.
- Host the app with Tauri 2: the Rust core in `apps/fanyi/src-tauri` owns
  window/lifecycle, commands and events, screenshots, OCR, dictionaries,
  preferences/presets, shortcuts, and external links.
- Expose the renderer contract through the `window.api` facade in
  `src/renderer/lib/tauri-api.ts`, backed by Tauri `invoke`/`listen`; install it
  unconditionally with no runtime host switch or injected bridge.
- Use one renderer Vite configuration for development and production builds;
  `tauri.conf.json` bundles the frontend `dist` and runtime resources.
- Target Windows first. macOS packaging (`.app`/DMG, signing, notarization,
  screen-recording permission flow) and exact dock/lifecycle parity are
  deferred.

## Consequences

- Main-process services live in Rust; there is no Node runtime in the core.
- Privileged work stays in Rust with minimal capabilities; the frontend gets
  only core window/event permissions it needs.
- `src/shared` holds types and query hooks consumed by the renderer; the Rust
  commands own state and validation.
- Windows is validated first; macOS release work remains open.
