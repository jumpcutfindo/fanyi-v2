# Development

## Toolchain pins and setup

- Node 24.22.3 (pinned in `.nvmrc`), pnpm 12.23.0 (`packageManager`); prefer
  the repo's pinned pnpm locally.
- Python 3.11 (pinned in `apps/python-ocr/.python-version`) with `uv` (see
  `apps/python-ocr/pyproject.toml`).
- Rust toolchain 1.100.1 for the Tauri scaffold; CI pins that version in the
  `rust` job (see [testing/README.md](./testing/README.md) for CI details).
- CI (`.github/workflows/main.yml`) reads `.nvmrc` for the app job and
  `apps/python-ocr/.python-version` for the python job.

Setup:

1. `pnpm install` — installs all workspaces and triggers `python-ocr`'s
   `uv sync --frozen` lifecycle, so `uv` must be installed first.
2. `pnpm build:ocr` — build the packaged OCR executable used by the app.
3. `pnpm dev` — start Electron + Vite (runs `build:conditional` first).

`uv sync` in `apps/python-ocr` installs/refreshes Python dependencies directly.

### Toolchain gotchas

- pnpm 11+ blocks unreviewed dependency install scripts and fails the install,
  so `pnpm-workspace.yaml` lists them under `allowBuilds`. It also sets
  `pmOnFail: ignore` to keep `pnpm-lock.yaml` a single document: a second
  document would hide every dependency from GitHub's dependency graph. Do not
  remove either setting without reading the comments there.
- `apps/python-ocr`'s `build:conditional` script uses `findstr`, so it is
  Windows-oriented; on macOS/Linux build explicitly with
  `pnpm --filter python-ocr build`.
- CI installs Node deps with `--frozen-lockfile`, so commit lockfile changes
  (`pnpm-lock.yaml`, and `Cargo.lock` for Rust changes). Do not hand-edit
  lockfiles.
- Dev user data may be written under `apps/fanyi/data` by the Python dev script;
  don't commit it. Electron dev runs use OS app data `fanyi-dev`, separate from
  production `fanyi` (see [architecture.md](./architecture.md)).

## Commands

Run from the repository root unless noted. `pnpm check` is the one command
that validates a change; `pnpm fix` is the only one that rewrites files.

- `pnpm check` — run the full gate in CI order: `lint`, `format:check`,
  `typecheck:node`, `typecheck:py`, `build:app`, `test`. It never modifies
  files and must leave a clean tree; run it before reporting work done.
- `pnpm fix` — apply mechanical fixes (ESLint autofix + Prettier for `fanyi`,
  `ruff --fix` + `ruff format` for `python-ocr`). Re-run `pnpm check` after.
- `pnpm install` — install all workspaces.
- `pnpm dev` — build the OCR executable if needed, then start Electron + Vite.
- `pnpm build` — build the OCR executable and package the Electron app
  (electron-builder). Avoid running casually; it is slow.
- `pnpm build:fanyi` — package the Electron app (`pnpm --filter fanyi build`).
- `pnpm build:ocr` — build the packaged OCR executable.
- `pnpm build:app` — type-check and bundle the app (`tsc && vite build`), no
  electron-builder packaging.
- `pnpm lint` — ESLint (`fanyi`, zero warnings) and `ruff check` (`python-ocr`).
- `pnpm format` — Prettier write (`fanyi`) and `ruff format` (`python-ocr`);
  prefer `pnpm fix` when fixing your changes.
- `pnpm format:check` — Prettier check (`fanyi`) and `ruff format --check`
  (`python-ocr`).
- `pnpm compile` — TypeScript typecheck (`tsc`) for `fanyi`.
- `pnpm typecheck:node` — type-check the node-side config files in
  `tsconfig.node.json` (`tsc -p tsconfig.node.json --noEmit`).
- `pnpm typecheck:py` — run pyright (basic mode) over `apps/python-ocr`.
- `pnpm test` — Vitest (`fanyi`) and pytest (`python-ocr`) together.
- `pnpm check:rust` — Rust gate for `apps/fanyi/src-tauri`: `cargo fmt
  --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test`.
- `pnpm --filter fanyi dev:tauri` — start the renderer-only Vite dev server on
  port 1420 for `tauri dev`.
- `pnpm --filter fanyi build:tauri` — type-check and build the renderer into
  `dist` with the Tauri Vite config.
- `pnpm --filter fanyi test` — Vitest in watch mode; `test:ci` for one run.
- `uv sync` in `apps/python-ocr` — install/refresh Python dependencies.

Test-specific commands and what each gate covers are in
[testing/README.md](./testing/README.md).

## Conventions — TypeScript / React

- Prettier: 2 spaces, single quotes, semicolons, `trailingComma: es5`, LF.
  Import order is enforced by `@ianvs/prettier-plugin-sort-imports`:
  relative imports first, then `@shared/*`, `@main/*`, `@renderer/*`.
  Tailwind classes are auto-sorted by the Tailwind Prettier plugin.
- Path aliases: `@main/*`, `@renderer/*`, `@shared/*` (defined in
  `vite.config.ts`, `vitest.config.ts`, and `tsconfig.json`).
- ESLint forbids importing `renderer` from `main` and vice versa. Put anything
  both sides need in `src/shared` (types, zod schemas, shared query hooks).
- Add IPC end to end: handler in `src/main/ipc.ts`, typed wrapper on
  `window.api` in `src/main/preload.ts`, shared types in `src/shared/types/*`,
  and a React Query hook for the renderer.
- Data fetching uses TanStack Query with one hook per file under
  `src/renderer/features/<feature>/queries/` (`*.query.ts` / `*.mutation.ts`).
- Client state uses Zustand stores in `src/renderer/stores/useXStore.ts`.
  Hooks use the `*.hook.tsx` suffix; utilities use `*.util.ts`.
- UI primitives live in `src/renderer/components/ui` (shadcn); prefer them
  over new one-off components. Feature components live beside their feature.
- TypeScript is strict (`strict`, `noUnusedLocals`, `noUnusedParameters`).
  Avoid `any`; existing tests use it behind an eslint-disable comment.

## Conventions — Python

- Ruff with 2-space indent, double quotes, LF (`apps/python-ocr/pyproject.toml`).
  Run `pnpm --filter python-ocr lint` and `format` after changes.
- TypedDict payloads live in `app/types.py`; keep IPC message shapes in sync
  with `src/shared/types/ocr.ts`.
- Package-internal imports are relative (`from .types import ...`).
- `apps/python-ocr/README.md` still mentions `easyocr`; the current engine is
  PaddleOCR — trust the code and `pyproject.toml` over that README.
