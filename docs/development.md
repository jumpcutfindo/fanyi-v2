# Development

## Setup

Toolchain versions are pinned in `.nvmrc`, `packageManager` in `package.json`,
`apps/python-ocr/.python-version`, and the Rust job in
`.github/workflows/main.yml` (see also `apps/python-ocr/pyproject.toml`).

1. Install `uv`, then run `pnpm install` — the install triggers `python-ocr`'s
   `uv sync --frozen` lifecycle.
2. `pnpm build:ocr` — build the packaged OCR executable used by the app.
3. `pnpm dev` — start Electron + Vite (builds OCR conditionally first).

`uv sync` in `apps/python-ocr` installs/refreshes Python dependencies directly.

### Gotchas

- `apps/python-ocr`'s `build:conditional` uses Windows `findstr`; on
  macOS/Linux build explicitly with `pnpm --filter python-ocr build`.
- CI installs with `--frozen-lockfile`, so commit lockfile changes
  (`pnpm-lock.yaml`, `apps/python-ocr/uv.lock`, `Cargo.lock`) and never
  hand-edit them.
- `pnpm-workspace.yaml` approves dependency install scripts and documents the
  lockfile settings; read its comments before changing it.
- Dev user data may be written under `apps/fanyi/data` by the Python dev
  script; don't commit it. Electron dev runs use an isolated dev user-data
  directory, separate from production (see `src/main/utils/dev-user-data.ts`).

## Tauri / Native OCR prerequisites

The Tauri host is in `apps/fanyi/src-tauri`; Electron remains the shippable
host until S2-10. Native OCR (`ocr-rs` 2.4.1 + MNN) needs:

- Node 24 (`node scripts/provision-rust.mjs`) and `tar` (bsdtar on Windows).
- Network access once to download the pinned MNN prebuilt archive, the pinned
  `libclang` 18.1.1 wheel on Windows, and the pinned PP-OCRv6 small model
  files. All are verified by SHA-256; native tools cache in the gitignored
  `apps/fanyi/src-tauri/.rust-deps/` and model payloads in the gitignored
  `apps/fanyi/src-tauri/resources/ocr/v6-small/`.
- On Linux: `libclang-dev` (CI installs it) plus the Tauri/X11 system
  packages listed in `.github/workflows/main.yml`.
- On Windows: MSVC Build Tools; no system LLVM install is required because the
  script provisions `libclang.dll`. The crate builds with the static MSVC CRT
  (`+crt-static` in `.cargo/config.toml`) to match MNN's prebuilt libraries
  and avoid the `LNK4098` CRT mismatch.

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

- `pnpm install` - install all workspaces.
- `pnpm dev` - build OCR if needed, then start Electron + Vite.
- `pnpm setup:rust` - provision pinned MNN prebuilt and libclang for Tauri.
- `pnpm check` - full validation gate; never modifies files and must leave a
  clean tree.
- `pnpm fix` - apply mechanical lint/format fixes; re-run `pnpm check` after.
- `pnpm check:rust` - provision native OCR build inputs, then run the Rust gate
  (`fmt`, `clippy -D warnings`, `test`) for `apps/fanyi/src-tauri`.
- `pnpm --filter fanyi tauri build` - build the release Windows NSIS installer
  (requires `pnpm setup:rust`; see [packaging.md](./packaging.md)).
- `pnpm build` - build OCR and package the Electron app; slow, avoid casually.

## Conventions — TypeScript / React

- ESLint forbids importing `renderer` from `main` and vice versa. Put anything
  both sides need in `src/shared` (types, zod schemas, shared query hooks).
- Add IPC end to end: handler in `src/main/ipc.ts`, typed wrapper on
  `window.api` in `src/main/preload.ts`, shared types in `src/shared/types/*`,
  and a React Query hook for the renderer.
- Data fetching uses TanStack Query with one hook per file under
  `src/renderer/features/<feature>/queries/` (`*.query.ts` / `*.mutation.ts`).
- Client state uses Zustand stores in `src/renderer/stores/useXStore.ts`.
  Hooks use the `*.hook.tsx` suffix; utilities use `*.util.ts`; unit tests are
  colocated as `*.test.ts` / `*.test.tsx`.
- UI primitives live in `src/renderer/components/ui` (shadcn); prefer them
  over new one-off components. Feature components live beside their feature.
- TypeScript is strict. Avoid `any`; existing tests use it behind an
  eslint-disable comment.

## Conventions — Python

- TypedDict payloads live in `apps/python-ocr/app/types.py`; keep IPC message
  shapes in sync with `src/shared/types/ocr.ts`.
- Package-internal imports are relative (`from .types import ...`).
- `apps/python-ocr/README.md` still mentions `easyocr`; the current engine is
  PaddleOCR — trust the code and `pyproject.toml` over that README.
