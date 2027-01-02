# AGENTS.md

Guides AI agents working in this repository.

## Project

Fanyi is a desktop app (Tauri 2 + React 19 + TypeScript + Vite) for
translating on-screen Chinese text to English. The repository root is the app,
with one `src/` tree:

- `src/renderer` — React UI and the `window.api` facade in
  `src/renderer/lib/tauri-api.ts` backed by Tauri commands and events.
- `src/shared` — shared types and query hooks.
- `src/tauri` — Rust/Tauri host (Cargo crate, Tauri config, capabilities,
  resources, and tests). The Rust core owns window/lifecycle, shortcuts,
  screenshot capture, native in-process OCR (`ocr-rs` + MNN with bundled
  PP-OCRv6 small models), CEDICT and local dictionaries with `jieba-rs`
  segmentation, preferences/presets, and all privileged work.

Start at [docs/README.md](docs/README.md) for the map of docs; the rules below
are the non-negotiables.

## Validation gate

1. `pnpm check` — run before reporting work done. It runs the JS/TS CI checks
   from `package.json`, never modifies files, and must leave a clean tree
   (`git status --porcelain` empty).
2. `pnpm fix` — run first when the change is mechanical (formatting/lint); it
   rewrites files, so re-run `pnpm check` afterwards.
3. `pnpm check:rust` — required whenever `src/tauri` changes. It
   provisions pinned MNN/libclang inputs and PP-OCRv6 model payloads
   automatically (see [docs/development.md](docs/development.md)); the Rust CI
   jobs cover Linux and Windows.
4. State which checks you ran and their results. If a check could not run, say
   why instead of claiming success.

Testing rules and manual verification procedures are in
[docs/testing/README.md](docs/testing/README.md); setup, main commands, and
conventions are in [docs/development.md](docs/development.md); the process
model, IPC, data paths, and security rules are in
[docs/architecture.md](docs/architecture.md).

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

- Do not edit generated or ignored output: `dist`, `node_modules`,
  `src/tauri/target`, `src/tauri/gen`, `src/tauri/.rust-deps`, downloaded OCR
  model payloads under `src/tauri/resources/ocr/v6-small/`, or installer output
  under `src/tauri/target/release/bundle`.
- Do not manually edit lockfiles (`pnpm-lock.yaml`, `Cargo.lock`); regenerate
  them with the project tooling and commit lockfile changes when dependencies
  change.
- Do not commit dev user data (`fanyi-dev`/`data`) or secrets.
- Avoid running `pnpm build` casually — it provisions native OCR inputs and
  packages the NSIS installer, which is slow.
- The shipped target is Windows x64 NSIS; macOS packaging (`.app`/DMG, signing,
  notarization, screen-recording permission flow) remains deferred.
- Ask before destructive or wide-reaching operations (`rm -rf`,
  `git reset --hard`, `git clean -fd`, database drops, mass rewrites), and
  investigate unknown files before deleting or overwriting them.
- Ask before pushing, tagging, releasing, or opening a pull request unless the
  user already asked for that action.

## Documentation maintenance

- Docs hold durable context the code cannot show: decisions and reasoning,
  trade-offs, procedures automation does not cover, conventions, security
  invariants, attribution, and the entry-point map.
- Update docs only when an existing doc becomes inaccurate, a durable decision
  or trade-off changes, or a manual procedure changes.
- Do not add behavior summaries that restate code, config values, file
  inventories, or tests; link to the owning code, config, or tests instead.
- Do not add volatile snapshots of build output or measurements (bundle or
  binary sizes, test counts) to docs; record relevant measurements in the PR
  when needed.
- A behavior-changing PR updates only the owning doc when those conditions
  apply; code, config, and tests are the source of truth for current behavior.
- Keep `AGENTS.md` short and link to the owning doc instead of repeating it.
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
