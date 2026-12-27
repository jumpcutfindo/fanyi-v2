# ADR 0002: OCR sidecar transport

Status: Accepted and implemented in Stage 2, S2-6 (stdio transport).

## Context

Electron originally spawned the Python OCR executable with extra pipes on fds
3/4 and 5 (newline-delimited JSON). Tauri's shell sidecar exposes only stdin,
stdout, and stderr; extra file descriptors are not portable through the plugin.
Stage 2 keeps the Python sidecar (PaddleOCR + jieba) and defers moving OCR to
Rust/ONNX to Stage 3.

## Decision

- Keep Python OCR through Stage 2.
- Replace the transport with newline-delimited JSON over stdin/stdout: commands
  on stdin, results on stdout prefixed with a per-line sentinel (`@fanyi:`), and
  JSON logs on stderr. Every line is flushed.
- `model_ready` carries protocol version 2; hosts reject a missing or different
  version with a clear message to rebuild the OCR sidecar. An executable that
  exits before the handshake is rejected the same way.
- Both hosts speak this protocol until cutover: Electron's main-process OCR
  service and the Tauri supervisor share the Python executable.
- Kill the process tree with the shell plugin's process-group/job-object
  support (`set_process_group(true)`, `kill_on_drop(true)`) rather than
  Electron's `detached`/`taskkill` logic.
- If the sentinel/stdout approach proves unreliable with real PaddleOCR output,
  fall back to loopback TCP on `127.0.0.1:0` with an env-provided port and
  token, NDJSON both ways, and logs on stderr.

## Consequences

- `AppFD` and the fd-based branches in `main.py`, `app/ipc.py`, `app/logger.py`,
  and `app/types.py` are removed.
- Python stdout is reserved for sentinel data lines; logs never reassign or
  write to stdout.
- The supervisors tolerate noise on stdout, force/handle UTF-8, bound line
  sizes and results, and keep the async runtime free of blocking line parsing.
- Electron and Tauri keep the same OCR lifecycle and temp-file semantics; the
  Rust supervisor lives in `services/ocr.rs`.
- The loopback fallback adds a local socket and handshake, so it is not used
  unless stdout framing fails testing (it did not).
