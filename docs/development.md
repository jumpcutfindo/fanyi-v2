# Development

## Setup

Toolchain versions are pinned in `.nvmrc`, `packageManager` in `package.json`,
and the Rust job in `.github/workflows/main.yml` (Rust 1.100.1 with `rustfmt`
and `clippy`).

1. Run `pnpm install`.
2. Run `pnpm setup:rust` once to provision the pinned MNN prebuilt, `libclang`
   for bindgen, and PP-OCRv6 small model files (network access is needed once;
   see [ocr.md](./ocr.md)).
3. Run `pnpm dev` — provisions native OCR inputs if needed, then starts the
   Tauri app with the Vite renderer dev server on `http://localhost:1420`.

### Gotchas

- CI installs with `--frozen-lockfile`, so commit lockfile changes
  (`pnpm-lock.yaml`, `Cargo.lock`) and never hand-edit them.
- `pnpm-workspace.yaml` approves dependency install scripts and documents the
  lockfile settings; read its comments before changing it.
- Dev app data lives under `<data_dir>/fanyi-dev` (`%APPDATA%\fanyi-dev` on
  Windows), separate from production `<data_dir>/fanyi`
  (`%APPDATA%\fanyi`). Never touch production app data during development or
  smoke tests.

## Tauri and native OCR prerequisites

The Tauri host is in `apps/fanyi/src-tauri`. Native OCR (`ocr-rs` 2.4.1 + MNN)
needs:

- Node 24 (`node scripts/provision-rust.mjs`) and `tar` (bsdtar on Windows).
- Network access once to download the pinned MNN prebuilt archive, the pinned
  `libclang` wheel on Windows, and the pinned PP-OCRv6 small model files. All
  are verified by SHA-256; native tools cache in the gitignored
  `apps/fanyi/src-tauri/.rust-deps/` and model payloads in the gitignored
  `apps/fanyi/src-tauri/resources/ocr/v6-small/`.
- On Linux: `libclang-dev` (CI installs it) plus the Tauri/X11 system packages
  listed in `.github/workflows/main.yml`.
- On Windows: MSVC Build Tools; no system LLVM install is required because the
  script provisions `libclang.dll`. The crate builds with the static MSVC CRT
  (`+crt-static` in `.cargo/config.toml`) to match MNN's prebuilt libraries and
  avoid the `LNK4098` CRT mismatch.

Run `pnpm setup:rust` after changing `scripts/provision-rust.mjs`, or just
`pnpm check:rust` (it provisions first, then runs `cargo fmt --check`,
`cargo clippy --all-targets -- -D warnings`, and `cargo test`). Direct
`cargo` commands from the repository root work once provisioned because
`.cargo/config.toml` points `MNN_LIB_DIR`, `MNN_INCLUDE_DIR`, and
`LIBCLANG_PATH` at the cache.

The dictionary core reads the tracked `apps/fanyi/public/cedict_ts.u8` in dev;
production bundles it as `resource_dir()/cedict_ts.u8` via
`src-tauri/tauri.conf.json`. Local dictionaries are JSON files under
`<app_data_dir>/dictionaries/<id>.json` (dev uses the isolated `fanyi-dev`
directory). OCR segmentation uses `jieba-rs` 0.12.1 (default-dict feature)
with a tokenizer built lazily in a blocking task from the embedded jieba
dictionary plus the default and local dictionary headwords.

OCR models are provisioned into `apps/fanyi/src-tauri/resources/ocr/v6-small/`
(PP-OCRv6 small detection, recognition, and charset; the downloaded payloads
are gitignored while `README.md` and `SHA256SUMS` stay tracked). Dev reads them
from that manifest path; production resolves them from Tauri's resource
directory, which bundles only the three model/charset files. Third-party
notices and license texts are tracked at
`apps/fanyi/src-tauri/resources/THIRD-PARTY-NOTICES.md` and
`apps/fanyi/src-tauri/resources/licenses/` and ship at the install root. See
[packaging.md](./packaging.md) for the installer, resource layout, and
verification steps.

## Main commands

Run from the repository root. The full script list lives in `package.json` and
`apps/fanyi/package.json`.

- `pnpm install` — install the workspace.
- `pnpm dev` — provision native OCR inputs, then start the Tauri app + Vite.
- `pnpm dev:tauri` — start the Tauri app without provisioning first.
- `pnpm setup:rust` — provision pinned MNN prebuilt, libclang, and OCR models.
- `pnpm check` — full JS/TS validation gate; never modifies files and must
  leave a clean tree.
- `pnpm fix` — apply mechanical lint/format fixes; re-run `pnpm check` after.
- `pnpm check:rust` — provision native OCR build inputs, then run the Rust gate
  (`fmt`, `clippy -D warnings`, `test`) for `apps/fanyi/src-tauri`.
- `pnpm build` — provision native OCR inputs and build the release Windows NSIS
  installer (slow; see [packaging.md](./packaging.md)).
- `pnpm build:tauri` — run the Tauri release build without provisioning first.
- `pnpm build:app` — type-check and build the renderer (`dist`) only.
- `pnpm test` — run the Vitest suite once.

## Conventions — TypeScript / React

- The renderer talks to Rust only through the `window.api` facade in
  `src/renderer/lib/tauri-api.ts`; it is installed unconditionally before React
  renders and must not assume a Node runtime or injected bridge.
- Add IPC end to end: Rust command/event in `apps/fanyi/src-tauri/src` with
  registration in `lib.rs`, a typed method on the facade, shared types in
  `src/shared/types/*`, and a React Query hook for the renderer. Binary
  payloads (screenshots, OCR input) cross as `ArrayBuffer`/`Uint8Array` or
  raw `tauri::ipc::Response`, never base64; events carry JSON only.
- Data fetching uses TanStack Query with one hook per file under
  `src/renderer/features/<feature>/queries/` (`*.query.ts` / `*.mutation.ts`).
- Client state uses Zustand stores in `src/renderer/stores/useXStore.ts`.
  Hooks use the `*.hook.tsx` suffix; utilities use `*.util.ts`; unit tests are
  colocated as `*.test.ts` / `*.test.tsx`.
- UI primitives live in `src/renderer/components/ui` (shadcn); prefer them
  over new one-off components. Feature components live beside their feature.
- TypeScript is strict. Avoid `any`; existing tests use it behind an
  eslint-disable comment.

## Conventions — Rust

- Follow the Rust rules, skills, and project gates in
  [rust/README.md](./rust/README.md) and the process/security conventions in
  [architecture.md](./architecture.md).
- Keep privileged work (filesystem, shortcuts, store writes, external links,
  screenshot/OCR) in Rust; keep Tauri capabilities minimal and validate command
  arguments in Rust.
- Services and commands return explicit `Result<_, String>` errors with
  actionable messages; startup failures log to stderr and exit without
  overwriting user data.
