# ADR 0005: Native in-process OCR with ocr-rs + MNN

Status: Accepted (implemented in Stage 2, S2-6). Supersedes
[ADR 0002](./0002-ocr-transport.md) for the Tauri host; Electron keeps its
Python OCR sidecar until S2-10.

## Context

Until S2-6 the OCR host was a PyInstaller-packaged Python sidecar (PaddleOCR
+ jieba, ~238 MB executable, ~3.5 s startup, ~0.9-1.9 s per image) spawned by
Electron over extra stdio fds. Tauri has no Node runtime and its shell plugin
does not expose portable extra file descriptors, so the sidecar transport in
ADR 0002 is not viable for Tauri.

A spike on Windows x86_64 MSVC compared `ocr-rs` 2.4.1 with MNN and the
pre-converted PP-OCRv6 models:

| Profile | Models | Init | Median latency | Notes |
| --- | ---: | ---: | ---: | --- |
| PP-OCRv6 tiny | ~3.03 MiB | 2.8 ms | 47-85 ms | Japanese garbled |
| PP-OCRv6 small | ~14.96 MiB | 8.1 ms | 107-236 ms | Chinese/English accurate; Japanese and Finnish accurate |

Tiny models were rejected: Japanese recognition is unreliable. PP-OCRv6
small supports Simplified/Traditional Chinese, English, Japanese, and 46
Latin-script languages including Finnish.

## Decision

- Run OCR in-process in the Tauri core: `ocr-rs = "=2.4.1"` with MNN's static
  prebuilt runtime and the PP-OCRv6 small detection model, recognition model,
  and charset (`PP-OCRv6_small_det.mnn`, `PP-OCRv6_small_rec.mnn`,
  `ppocr_keys_v6_small.txt`) provisioned under
  `apps/fanyi/src-tauri/resources/ocr/v6-small/`. The model payloads are not
  committed; `scripts/provision-rust.mjs` downloads them from a pinned
  `ocr-rs` v2.4.1 commit and verifies their SHA-256 values, while checksums,
  notices, and licensing metadata stay tracked in git.
- Resolve models from the manifest resource tree in dev and from Tauri's
  `resource_dir()` in production. Keep a model-profile abstraction (relative
  detector, recognizer, and charset paths under `resources/ocr`) so future
  script-specific languages can add a PP-OCRv5 recognizer/charset pack while
  reusing the shared detector. PP-OCRv6 small is the default profile.
- `services/ocr.rs` exposes an `OcrEngine` trait (`recognize_png(&[u8]) ->
  Result<OcrResult, String>`) and an `MnnOcrEngine` implementation wrapping
  `ocr-rs`. Results map text, confidence, and polygon points (or the bbox
  corners when points are absent) into the existing `OcrResult` /
  `OcrResultItem` shape in original image pixels. OCR stays independent of
  dictionary types; `services/translator.rs` composes it with the dictionary
  service: `perform_ocr_with_screenshot` concatenates recognized item texts,
  segments them with the dictionary-aware `jieba-rs` tokenizer, and fills
  `segmented_text` plus strongly typed `Vec<DictionaryEntry>` translations
  from dictionary lookup across default and local dictionaries (see ADR 0003).
- `OcrService` owns the managed lifecycle: statuses `startup`, `available`,
  `unavailable`, `shutdown`; background/lazy engine initialization via
  `spawn_blocking`; retry on the next request after a failed initialization;
  serialized inference; a 30 s async timeout around inference; and
  `ocr-status-changed` events. Shutdown prevents new work, emits `shutdown`,
  and waits for any in-flight request (3 s grace). There is no child process,
  no temp PNG, no process-tree kill, and no idle process shutdown.
- The renderer sends raw PNG bytes as a `Uint8Array` invoke body to
  `perform_ocr_with_screenshot` (never base64); the command reads
  `InvokeBody::Raw` and returns `OcrResponse`. `get_ocr_status` returns the
  real service status.
- Do not add `tauri-plugin-shell` or an `externalBin` for OCR.
- **Build provisioning:** `ocr-rs`'s default build script downloads a mutable
  `dev` MNN prebuilt and extracts it with a broken PowerShell path on Windows.
  Instead, build `ocr-rs` with the `mnn-static` feature and provision pinned
  inputs outside Cargo:
  - `scripts/provision-rust.mjs` downloads the zibo-chen/MNN-Prebuilds
    prebuilt archive, verifies its pinned SHA-256, prepares static libraries,
    and extracts it into the gitignored
    `apps/fanyi/src-tauri/.rust-deps/mnn`.
  - On Windows the prebuilt MNN static library uses the static MSVC CRT
    (`/MT`). The crate enables `+crt-static` for Windows targets and `cc`
    compiles the `ocr-rs` wrapper with `/MT` as well, so the linker no longer
    emits the `LNK4098` LIBCMT/MSVCRT conflict and CRT allocations stay
    consistent. Linux/macOS keep the default CRT.
  - `libclang` for bindgen is a pinned PyPI `libclang` 18.1.1 wheel extracted
    to `.rust-deps/libclang/libclang.dll` on Windows; on Linux CI it comes from
    `libclang-dev` and the script links the system library into the same cache
    directory.
  - `.cargo/config.toml` sets `MNN_LIB_DIR`, `MNN_INCLUDE_DIR`, and
    `LIBCLANG_PATH` relative to the cache. `pnpm setup:rust` provisions
    explicitly; `pnpm check:rust` provisions automatically before
    fmt/clippy/test.
- **Licensing:** `ocr-rs`, MNN, and the PaddleOCR models/charsets are
  Apache-2.0. Consolidated attribution and license texts live in
  `apps/fanyi/src-tauri/resources/THIRD-PARTY-NOTICES.md` and
  `resources/licenses/` (Apache-2.0 plus the MIT licenses for `jieba-rs`,
  `pinyin_pro`, and `frizbee`), with model checksums in
  `resources/ocr/v6-small/` and packaging details in
  [packaging.md](../packaging.md).

## Consequences

- Tauri OCR avoids the Python runtime, PyInstaller size, fd protocol,
  subprocess cleanup, temp PNGs, and orphan-process risk. Latency is roughly
  an order of magnitude lower and bundled models are ~15 MiB.
- Electron keeps its existing Python sidecar and fd protocol until S2-10
  removes it; ADR 0002's stdio transport is not implemented.
- The Rust binary grows by the statically linked MNN runtime (~6-9 MiB
  stripped/release depending on optimizations) and the Windows build uses the
  static CRT; package/binary sizes are recorded in S2-6/S2-9 verification.
- Building the Tauri crate on a clean checkout now requires network access once
  for the pinned MNN archive (and libclang on Windows), or a warm
  `.rust-deps` cache, plus Node and `tar` (bsdtar on Windows). Linux CI uses
  `libclang-dev`; Windows Rust CI runs the same provisioning script.
- Model payloads in `apps/fanyi/src-tauri/resources/ocr/v6-small/` are
  downloaded at provision time from a pinned commit with pinned SHA-256 values;
  checksums, README, notices, and licenses remain tracked. Tauri's
  `bundle.resources` maps only the runtime model files plus the root
  `THIRD-PARTY-NOTICES.md` and `licenses/` (not the README/SHA256SUMS); the
  Windows NSIS installer is built and verified in
  [packaging.md](../packaging.md).
- Future language packs add recognizer/charset assets and a profile entry
  without changing the service/command API; accuracy on real Fanyi UI captures
  should still be checked as the corpus grows.
