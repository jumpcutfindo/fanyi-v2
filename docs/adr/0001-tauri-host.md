# ADR 0001: Tauri 2 as the desktop host

Status: Accepted (planned migration; Electron remains the shippable host
through Stage 2 until the cutover slice).

## Context

Fanyi's Electron host bundles Chromium and Node, and every main-process service
is TypeScript running on Node. Stage 1 already reduced memory and fixed
shutdown/lifecycle issues, but the host still carries a large runtime. The
renderer is already React 19 + Vite and can be served by an OS WebView.

## Decision

- Keep the React 19 renderer, TanStack Query, Zustand, and existing UI code.
- Migrate the host to Tauri 2 using a strangler pattern: the Tauri scaffold and
  facade live beside Electron, and Electron stays shippable until the final
  cutover.
- Target Windows first. macOS packaging and exact lifecycle/dock parity are
  deferred to a later slice.

## Consequences

- Main-process services must move to Rust (or disappear); there is no Node
  runtime in the Tauri core.
- `window.api` stays the renderer contract, backed by an Electron preload in
  Electron builds and a Tauri facade in Tauri builds.
- Both hosts coexist during the migration, so Vite keeps a separate
  renderer-only config for Tauri and the Electron config stays untouched.
- Windows is validated first; macOS release work remains open.
