# Development

## Setup

Toolchain versions are pinned in `.nvmrc`, `package.json`, and the CI
workflows (`.github/workflows/main.yml`, `.github/workflows/release.yml`). From
the repository root:

1. Run `pnpm install`.
2. Run `pnpm setup:rust` once to provision native OCR build inputs and models
   (network access is needed once; prerequisites and caching are in
   [ocr.md](./ocr.md) and [ADR 0005](./adr/0005-native-ocr.md)).
3. Run `pnpm dev` — provisions native inputs if needed, then starts the Tauri
   app with the Vite renderer dev server.

The full script list lives in `package.json`; packaging commands are in
[packaging.md](./packaging.md).

### Gotchas

- CI installs with `--frozen-lockfile`, so commit lockfile changes
  (`pnpm-lock.yaml`, `Cargo.lock`) and never hand-edit them.
- `pnpm-workspace.yaml` approves dependency install scripts and documents the
  lockfile settings; read its comments before changing it.
- Dev runs use the isolated `fanyi-dev` app data directory; never touch
  production `fanyi` data during development or smoke tests (see
  [architecture.md](./architecture.md#data-and-paths)).

## Conventions — TypeScript / React

- The renderer talks to Rust only through the `window.api` facade in
  `src/renderer/lib/tauri-api.ts`; it must not assume a Node runtime or
  injected bridge.
- Add IPC end to end: Rust command/event in `src/tauri/src` with registration
  in `lib.rs`, a typed method on the facade, shared types in
  `src/shared/types/*`, and a React Query hook for the renderer. Keep payloads
  and validation consistent with
  [architecture.md](./architecture.md#process-and-ipc-boundaries).
- Data fetching uses TanStack Query with one hook per file under
  `src/renderer/features/<feature>/queries/` (`*.query.ts` / `*.mutation.ts`).
- Client state uses Zustand stores in `src/renderer/stores/useXStore.ts`.
  Hooks use the `*.hook.tsx` suffix; utilities use `*.util.ts`; unit tests are
  colocated as `*.test.ts` / `*.test.tsx`.
- UI primitives live in `src/renderer/components/ui` (shadcn); prefer them
  over new one-off components. Feature components live beside their feature.
- TypeScript is strict. Avoid `any`; use an eslint-disable comment only where
  an existing test cast requires it.

## Conventions — Rust

- Follow the Rust rules, skills, and project gates in
  [rust/README.md](./rust/README.md), and the process/security conventions in
  [architecture.md](./architecture.md).
- Services and commands return explicit `Result<_, String>` errors with
  actionable messages.
- Use `log::warn!`/`log::error!` for failures and `log::trace!` for notable
  actions; never log OCR text, dictionary content, or screenshot bytes.
