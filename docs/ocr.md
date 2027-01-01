# OCR

OCR runs in-process inside the Tauri Rust core using `ocr-rs` 2.4.1 with the
static MNN runtime and bundled PP-OCRv6 small models. There is no external OCR
process, temp PNG, or idle process shutdown. The decision is recorded in
[adr/0005-native-ocr.md](./adr/0005-native-ocr.md).

## Engine and models

- `services/ocr.rs` defines an `OcrEngine` trait
  (`recognize_png(&[u8]) -> Result<OcrResult, String>`) and the
  `MnnOcrEngine` implementation wrapping `ocr-rs`.
- Model assets are described by `OcrModelProfile`: a shared detector plus
  recognizer/charset paths under `resources/ocr`. The default profile is
  `v6-small` with `v6-small/PP-OCRv6_small_det.mnn`,
  `v6-small/PP-OCRv6_small_rec.mnn`, and `v6-small/ppocr_keys_v6_small.txt`
  (~14.96 MiB total). The profile abstraction lets future script-specific
  language packs add a PP-OCRv5 recognizer/charset and reuse the shared
  detector.
- Recognized items map text, confidence, and polygon points (or bbox corners
  when points are absent) into `OcrResult` / `OcrResultItem` in original image
  pixel coordinates.
- PP-OCRv6 small covers Simplified and Traditional Chinese, English, Japanese,
  and 46 Latin-script languages including Finnish.

## Resources and provisioning

- `scripts/provision-rust.mjs` (run by `pnpm setup:rust` and `pnpm
  check:rust`) downloads pinned build inputs and models with SHA-256
  verification:
  - MNN prebuilt static runtime into gitignored
    `apps/fanyi/src-tauri/.rust-deps/mnn`, with `.cargo/config.toml` pointing
    `MNN_LIB_DIR` and `MNN_INCLUDE_DIR` at it. Windows builds use the static
    MSVC CRT (`+crt-static`) to match MNN and avoid the `LNK4098` mismatch.
  - `libclang` for bindgen: pinned PyPI wheel `libclang.dll` on Windows, or
    the system `libclang` (`libclang-dev` on Linux CI). `LIBCLANG_PATH` points
    at the cache.
  - PP-OCRv6 small model files into
    `apps/fanyi/src-tauri/resources/ocr/v6-small/` (`*.mnn` and the charset
    are gitignored; `README.md` and `SHA256SUMS` stay tracked).
- Dev resolves models from `apps/fanyi/src-tauri/resources`; production reads
  them from Tauri's `resource_dir()` under `ocr/v6-small/`. `tauri.conf.json`
  bundles only the three runtime files, not `README.md`/`SHA256SUMS`.
- Attribution and license texts for `ocr-rs`, MNN, and the PaddleOCR models
  (Apache-2.0) plus `jieba-rs`, `pinyin_pro`, and `frizbee` (MIT) are tracked
  in `apps/fanyi/src-tauri/resources/THIRD-PARTY-NOTICES.md` and
  `resources/licenses/` and ship at the install root. See
  [packaging.md](./packaging.md) for the installed layout and sizes.

## Service lifecycle and commands

`OcrService` owns the managed lifecycle:

- Statuses: `startup`, `available`, `unavailable`, `shutdown`; changes emit
  the JSON `ocr-status-changed` event from Rust.
- Initialization runs in the background/lazily via `spawn_blocking`; a failed
  initialization reports a clear missing/invalid model error, marks the
  service `unavailable`, and retries on the next request.
- Inference is serialized, with a 30 s async timeout around requests.
- Shutdown prevents new work, emits `shutdown`, and waits for in-flight work
  with a 3 s grace period; quit cleanup drains it before exit.
- Commands: `get_ocr_status` returns the real status;
  `perform_ocr_with_screenshot` accepts raw PNG bytes as the invoke body (no
  base64) and returns `OcrResponse`. `services/translator.rs` concatenates the
  recognized text, segments it with the dictionary-aware `jieba-rs` tokenizer,
  and fills `ocrResult.segmented_text` plus typed dictionary translations from
  default and local dictionary lookup (see [dictionary.md](./dictionary.md)).

## Testing

Automated Rust tests cover fake-engine status/lifecycle transitions,
initialization failure/retry, inference serialization/timeout, shutdown
draining, bbox/polygon mapping, model-path resolution, missing/invalid model
errors, and a real PP-OCRv6 small fixture on safe Chinese text. Manual desktop
verification steps are in [testing/README.md](./testing/README.md).
