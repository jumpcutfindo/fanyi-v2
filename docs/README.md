# Fanyi documentation

Durable notes for working on Fanyi. Start here when you need detail that
`AGENTS.md` deliberately keeps short.

| Read this when... | Document |
| --- | --- |
| You need the process model, folder layout, IPC flow, or dev vs prod paths | [architecture.md](./architecture.md) |
| You are setting up the repo, running commands, or following code conventions | [development.md](./development.md) |
| You are writing or running tests, checking what `pnpm check` and CI cover, or following the golden testing rules | [testing/README.md](./testing/README.md) |
| You need the vendored AI testing rules (unit/integration/component) | [testing/golden-testing-rules.md](./testing/golden-testing-rules.md) |
| You need the vendored AI rules for system-wide E2E tests | [testing/e2e-testing-best-practices.md](./testing/e2e-testing-best-practices.md) |
| You are changing Electron packaging, resources, or release output | [packaging.md](./packaging.md) |
| You are touching the Python OCR sidecar, its protocol, lifecycle, or build | [ocr.md](./ocr.md) |
| You are touching CEDICT, pinyin, fuzzy search, local dictionaries, or `entry_change` | [dictionary.md](./dictionary.md) |
| You are working on the Tauri 2 scaffold or planning a Stage 2 migration slice | [tauri-migration.md](./tauri-migration.md) |
| You are writing, reviewing, or porting Rust (skills and rules) | [rust/README.md](./rust/README.md) |
| You need the BeautifulRust skill for writing/changing Rust | [rust/skills/rust-best-practices/SKILL.md](./rust/skills/rust-best-practices/SKILL.md) |
| You need the BeautifulRust skill for reviewing Rust | [rust/skills/rust-review/SKILL.md](./rust/skills/rust-review/SKILL.md) |
| You need the BeautifulRust skill for porting code to Rust | [rust/skills/rust-port/SKILL.md](./rust/skills/rust-port/SKILL.md) |
| You want the decision record for the Tauri host | [adr/0001-tauri-host.md](./adr/0001-tauri-host.md) |
| You want the decision record for the OCR transport plan | [adr/0002-ocr-transport.md](./adr/0002-ocr-transport.md) |
| You want the decision record for porting dictionaries to Rust | [adr/0003-dictionary-in-rust.md](./adr/0003-dictionary-in-rust.md) |

Tauri docs describe the Stage 2 strangler migration. Electron remains the
shippable host until the cutover slice; see
[tauri-migration.md](./tauri-migration.md).
