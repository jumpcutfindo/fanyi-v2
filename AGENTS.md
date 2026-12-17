# AGENTS.md

Guides AI agents working in this repository.

## Project

Fanyi is a desktop app (Electron) for translating on-screen Chinese text to
English. It is a pnpm monorepo with two apps:

- `apps/fanyi` — Electron + React 19 + TypeScript + Vite. Main process code is
  in `src/main`, the `window.api` preload bridge in `src/main/preload.ts`, the
  React UI in `src/renderer`, and shared types/queries in `src/shared`.
  `src-tauri` is a Tauri 2 scaffold for the Stage 2 migration; Electron remains
  the shippable host.
- `apps/python-ocr` — Python 3.11 OCR sidecar (PaddleOCR + jieba), managed with
  `uv` and packaged with PyInstaller into `fanyi_ocr`. It talks to the Electron
  main process over extra stdio pipes (fds 3/4, logs on 5) using
  newline-delimited JSON.

## Read this when...

Start at [docs/README.md](docs/README.md) for the full index.

| Topic | Document |
| --- | --- |
| Process layout, IPC flow, services, dev vs prod paths | [docs/architecture.md](docs/architecture.md) |
| Toolchain, setup, all commands, code conventions, gotchas | [docs/development.md](docs/development.md) |
| Vitest, pytest, Rust tests, CI jobs, manual package checks | [docs/testing/README.md](docs/testing/README.md) |
| Electron packaging, asar, NSIS, resources, CEDICT, OCR exe | [docs/packaging.md](docs/packaging.md) |
| Python OCR sidecar, fd protocol, lifecycle, temp cleanup | [docs/ocr.md](docs/ocr.md) |
| CEDICT, pinyin, Fuse search, local JSON dictionaries | [docs/dictionary.md](docs/dictionary.md) |
| Tauri 2 scaffold status, Electron-to-Tauri mapping, slice rules | [docs/tauri-migration.md](docs/tauri-migration.md) |
| Writing, reviewing, or porting Rust | [docs/rust/README.md](docs/rust/README.md) |
| Decision records | [ADRs](docs/README.md) |

## Validation gate

1. `pnpm check` — run before reporting work done. It runs `lint`,
   `format:check`, `typecheck:node`, `typecheck:py`, `build:app`, and `test`
   in CI order, never modifies files, and must leave a clean tree
   (`git status --porcelain` empty).
2. `pnpm fix` — run first when the change is mechanical (formatting/lint); it
   rewrites files, so re-run `pnpm check` afterwards.
3. `pnpm check:rust` — required whenever `apps/fanyi/src-tauri` changes.
4. State which checks you ran and their results. If a check could not run, say
   why instead of claiming success.

Details on what the gate covers and what needs manual verification are in
[docs/testing/README.md](docs/testing/README.md). The full command list is in
[docs/development.md](docs/development.md).

**Testing rules for agents:** anyone writing or reviewing tests must follow
the golden testing rules at
[docs/testing/golden-testing-rules.md](docs/testing/golden-testing-rules.md)
(unit, integration, component, and API tests), and use
[docs/testing/e2e-testing-best-practices.md](docs/testing/e2e-testing-best-practices.md)
for system-wide end-to-end tests that span multiple processes. Cite the
violated rule number when reviewing tests.

**Rust agent rules:** anyone writing, reviewing, or porting Rust code must
follow the vendored BeautifulRust skills at `.agents/skills` — the skill IDs
are `rust-best-practices` (writing/changes), `rust-review` (reviews), and
`rust-port` (ports), auto-discovered by Agent Skills-compatible agents. Start
at [docs/rust/README.md](docs/rust/README.md); keep the project gates
(`pnpm check:rust`) and repo rules where they differ.

## Safety and repository rules

- Do not edit generated or ignored output: `dist`, `dist-electron`, `release`,
  `build`, `node_modules`, `apps/fanyi/src-tauri/target`, and the packaged
  `fanyi_ocr` executable.
- Do not manually edit lockfiles (`pnpm-lock.yaml`, `apps/python-ocr/uv.lock`,
  `Cargo.lock`); regenerate them with the project tooling and commit lockfile
  changes when dependencies change.
- Do not commit dev user data (`apps/fanyi/data`) or secrets.
- Avoid running `pnpm build` casually — it packages the app via electron-builder
  and is slow.
- The OCR executable is platform-specific; rebuild it on the OS you target.
- Ask before destructive or wide-reaching operations (`rm -rf`,
  `git reset --hard`, `git clean -fd`, database drops, mass rewrites), and
  investigate unknown files before deleting or overwriting them.
- Ask before pushing, tagging, releasing, or opening a pull request unless the
  user already asked for that action.

## Documentation maintenance

- Docs in `docs/` own the detail; keep `AGENTS.md` short and link to the owning
  doc instead of repeating it.
- A behavior-changing PR must update the owning doc (architecture, development,
  testing, packaging, OCR, dictionary, or Tauri migration) in the same change.
- Keep links relative to the file's location and use LF Markdown with no
  frontmatter.

## Commit strategy

- Use [Conventional Commits](https://www.conventionalcommits.org/) for commit
  messages and pull request titles.
- Format: `<type>(<optional scope>): <summary>`, e.g.
  `feat(dictionary): add bulk import` or `fix: handle empty OCR result`.
- Common types: `feat`, `fix`, `docs`, `refactor`, `test`, `perf`, `build`,
  `ci`, `chore`, `style`. Use a scope only when it clarifies the area
  (`dictionary`, `ocr`, `tabs`, `settings`, ...).
- Summary is imperative, lowercase, and short (about 72 characters or less).
  No trailing period.
- Mark breaking changes with `!` after the type/scope and explain them in the
  commit body or PR description.
- Reference issues/PRs with the existing `(#123)` suffix style when relevant,
  e.g. `fix: missing definitions (#72)`.
- Keep commits focused on a single logical change; do not mix unrelated
  refactors, formatting churn, or dependency bumps.
- PR titles must follow the same convention, since commits land on `main` via
  squash-style merges.
- Stage only files that belong to the requested change and inspect
  `git status`, `git diff`, and recent history before committing.
