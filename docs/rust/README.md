# Rust development rules and skills

BeautifulRust teaches agents to write, review, and port idiomatic Rust. This
repo vendors the three BeautifulRust Agent Skills for upcoming Rust work in
`apps/fanyi/src-tauri` (the Stage 2 Tauri migration; see
[../tauri-migration.md](../tauri-migration.md)).

The skills live under `.agents/skills/` so OpenCode and other Agent
Skills-compatible agents (Codex, Copilot, Cursor, Gemini) discover them
automatically. The directory names are the skill IDs:
`rust-best-practices`, `rust-review`, and `rust-port`.

## Skills

| Skill ID | When to use |
| --- | --- |
| [rust-best-practices](../../.agents/skills/rust-best-practices/SKILL.md) | Writing, changing, refactoring, or debugging Rust. Includes `references/` digests of the Rust API guidelines, Effective Rust, Rust design patterns, Microsoft and Google guidelines. |
| [rust-review](../../.agents/skills/rust-review/SKILL.md) | Reviewing a file, crate, or diff. Report findings with locations and rule citations. |
| [rust-port](../../.agents/skills/rust-port/SKILL.md) | Porting Python, C, C++, Go, or JavaScript to Rust. Port tests first. Relevant to the planned Python dictionary and OCR ports. |

## Source and license

Vendored from [morganlinton/BeautifulRust](https://github.com/morganlinton/BeautifulRust)
at pinned commit `355776404b0a115df476401f86e3cbe2bc9cd15d` (2026-12-10),
MIT License, Copyright (c) 2026 Morgan Linton. The license text is in
[LICENSE-beautiful-rust.md](./LICENSE-beautiful-rust.md).

The remaining `SKILL.md` and `references/` bodies under `.agents/skills/` are
unmodified from that commit (only line endings were normalized to LF). The
Bevy digest reference is intentionally omitted because this repo does not use
Bevy; Bevy mentions in the vendored skill text are upstream guidance that does
not apply here.
Upstream-only material — evals, scripts, benchmarks, MCP server, examples,
plugin manifests, assets, and lints — is not vendored. In particular, the
upstream [lints/](https://github.com/morganlinton/BeautifulRust/tree/355776404b0a115df476401f86e3cbe2bc9cd15d/lints)
config is for reference only and is not enabled in `Cargo.toml`.

## How this applies here

- Prefer these skills when working on Rust in `apps/fanyi/src-tauri`.
- Keep the existing project gates: `cargo fmt`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test`, and `pnpm check:rust`.
- Apply repo rules over generic advice where they differ: minimal Tauri
  capabilities and Rust-owned privileged work (see
  [../tauri-migration.md](../tauri-migration.md) and
  [ADR 0001](../adr/0001-tauri-host.md)), no unnecessary `unsafe`, and explicit
  error handling for commands and services.
- Dictionary and OCR choices follow the recorded decisions in
  [ADR 0003](../adr/0003-dictionary-in-rust.md) and
  [ADR 0005](../adr/0005-native-ocr.md) (Electron's Python fd/sidecar
  transport in [ADR 0002](../adr/0002-ocr-transport.md) is superseded for
  Tauri).
