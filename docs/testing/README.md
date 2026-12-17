# Testing and validation

## Testing rules for AI

These rules are vendored unmodified from
[goldbergyoni/golden-testing-rules-for-ai](https://github.com/goldbergyoni/golden-testing-rules-for-ai)
at pinned commit `c47c8d051fb65d67e83e09f61c7e28d25cb587fa` (MIT License,
Copyright (c) 2024 Yoni Goldberg; see
[LICENSE-golden-testing-rules.md](./LICENSE-golden-testing-rules.md)). Follow
them whenever you write or review tests:

- **Unit, integration, component, API, and service tests** (including our
  Vitest and pytest tests with mocked Electron/Python collaborators):
  [golden-testing-rules.md](./golden-testing-rules.md). When you find a
  violation, cite the violated rule number.
- **System-wide end-to-end tests** that span multiple processes and do not
  mock the backend: [e2e-testing-best-practices.md](./e2e-testing-best-practices.md).
  Do not apply the E2E rules to unit/component tests with mocked backends.

The vendored files are not repo-specific; they apply on top of the layout and
commands below. The only intentional formatting additions are the attribution
headers.

## Test stacks and layout

- **Vitest** (`fanyi`): `pnpm --filter fanyi test` runs in watch mode;
  `pnpm --filter fanyi test:ci` runs once. Config is `vitest.config.ts`
  (`jsdom`, globals, `src/test/setup.ts` with `@testing-library/jest-dom`).
  Tests are colocated as `*.test.ts` / `*.test.tsx` next to the source, under
  `apps/fanyi/src/main/services` (Electron services), `src/main/utils`,
  `src/renderer` (hooks, stores, pages, utils, the Tauri facade), and
  `src/shared/queries`. There is no shared fixture directory; tests mock
  Electron modules and build their own inline data.
- **pytest** (`python-ocr`): `pnpm --filter python-ocr test` runs
  `uv run pytest`. Tests live in `apps/python-ocr/tests/test_*.py`
  (`test_engine.py`, `test_processor.py`, `test_utils.py`). They use inline
  mocks and `pytest-mock` (`mocker`) rather than fixture files; `Processor`
  tests patch `Dictionary`, `OCRAnalyzer`, and `ipc`, and `utils` tests patch
  `sys._MEIPASS` and `rmtree`/`glob` to verify `_MEI*` cleanup. `pyproject.toml`
  sets `pythonpath = ["."]`.
- **Rust** (`apps/fanyi/src-tauri`): `pnpm check:rust` runs `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings`, and `cargo test`. Unit tests are
  inline in `src/lib.rs` and cover the scaffold's preference defaults and OCR
  status contract. Follow the vendored Rust skills for Rust tests and ports
  ([../rust/README.md](../rust/README.md)).

## What `pnpm check` covers

`pnpm check` runs `lint`, `format:check`, `typecheck:node`, `typecheck:py`,
`build:app`, and `test` (Vitest + pytest). It does not run `check:rust`,
electron-builder, or the OCR executable build. See
[development.md](../development.md) for the full command list.

## Manual package verification

The automated gate does not exercise packaging or real OCR. Verify manually
when changing packaging, the OCR sidecar, or resources:

- `pnpm build:ocr && pnpm build:fanyi` produces the installer (NSIS on Windows,
  DMG on macOS, AppImage on Linux per `electron-builder.json5`).
- Install and launch the packaged app; confirm CEDICT loads from resources
  outside `app.asar` and the OCR executable starts from resources.
- Run an OCR request against a real screenshot and confirm dictionary lookup
  works.
- Quit the app and confirm no `fanyi_ocr` process or `_MEI*` temp folder remains.
  See [packaging.md](../packaging.md) and [ocr.md](../ocr.md) for the layout.

## CI jobs

CI (`.github/workflows/main.yml`) has three jobs:

- **app** — takes Node from `.nvmrc`, installs pnpm from `packageManager`
  (12.23.0), installs `uv` (required because `pnpm install` triggers
  `python-ocr`'s `uv sync --frozen` lifecycle), then runs `lint`,
  `format:check`, `typecheck:node`, `typecheck:py`, `build:app`, and
  `test:ci` (Vitest only; pytest runs in the `python` job). Both type checks run
  here because they need node deps, and pyright additionally needs the uv venv
  that `pnpm install` creates. Installs Node deps with `--frozen-lockfile`, so
  commit lockfile changes.
- **python** — takes Python from `apps/python-ocr/.python-version` (3.11), has
  no node deps, runs `uv sync --frozen`, then `ruff check`,
  `ruff format --check`, and `pytest`.
- **rust** — runs on `ubuntu-latest` with a pinned toolchain (`1.100.1`) plus
  the Linux Tauri system libraries, then `cargo fmt --check`, `cargo clippy
  --all-targets -- -D warnings`, and `cargo test` against
  `apps/fanyi/src-tauri/Cargo.toml`. The scaffold has no `externalBin` yet, so
  no OCR executable is needed for this job (see
  [tauri-migration.md](../tauri-migration.md)).
