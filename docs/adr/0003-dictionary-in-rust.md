# ADR 0003: Port dictionary logic to Rust

Status: Accepted for planning; not implemented yet. Dictionaries are still
implemented in TypeScript under `src/main/services/dictionary.ts`.

## Context

Under Electron, dictionary logic runs in Node: CEDICT parsing, pinyin
conversion with `pinyin-pro`, definition linking, Fuse.js search, zod
validation, per-dictionary JSON files, and `entry_change` notifications to the
Python OCR sidecar. Tauri has no Node runtime in the core.

## Decision

Port the dictionary service to Rust in Stage 2, split into a read-only slice
(default CEDICT loading, search, parity fixtures) and a later CRUD slice
(local dictionaries and OCR sync). Do not keep a Node dictionary sidecar and do
not move dictionary search into the renderer.

## Consequences

- The Rust port replaces `fuse.js` and `pinyin-pro` with Rust equivalents, so
  search and pinyin behavior may differ slightly; parity fixtures on a fixed
  query set are required and accepted differences must be documented.
- Local dictionaries remain JSON files under
  `<app_data_dir>/dictionaries`, matching the Electron location.
- `entry_change` calls the OCR supervisor directly in Rust instead of crossing
  a process boundary.
- A Node sidecar is avoided (no extra runtime and memory cost); moving ~10 MB
  CEDICT and derived maps into the webview is avoided (keeps Stage 1 memory
  gains).
