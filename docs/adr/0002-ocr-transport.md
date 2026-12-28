# ADR 0002: OCR sidecar transport

Status: Superseded for Tauri by [ADR 0005](./0005-native-ocr.md) (native
in-process OCR with `ocr-rs` + MNN). Electron keeps its existing Python sidecar
over fds 3/4/5 until S2-10 cutover; the stdio transport below was never
implemented.

## Context

Today Electron spawns the Python OCR executable with extra pipes on fds 3/4
and 5 (newline-delimited JSON). Tauri's shell sidecar exposes only stdin,
stdout, and stderr; extra file descriptors are not portable through the plugin.
Stage 2 keeps the Python sidecar (PaddleOCR + jieba) and defers moving OCR to
Rust/ONNX to Stage 3.

## Decision

- Keep Python OCR through Stage 2.
- Replace the transport with newline-delimited JSON over stdin/stdout: commands
  on stdin, results on stdout prefixed with a per-line sentinel (for example
  `@fanyi:<json>`) so native PaddleOCR output cannot be mistaken for data, and
  JSON logs on stderr.
- If the sentinel/stdout approach proves unreliable with real PaddleOCR output,
  fall back to loopback TCP on `127.0.0.1:0` with an env-provided port and
  token, NDJSON both ways, and logs on stderr.
- Kill the process tree with the shell plugin's process-group/job-object
  support rather than Electron's `detached`/`taskkill` logic.

## Consequences

- `AppFD` and the fd-based branches in `main.py`, `app/ipc.py`, and
  `app/logger.py` go away when the slice lands.
- The Rust supervisor must tolerate noise on stdout, force UTF-8, and handle
  large single-line results without blocking the async runtime.
- A protocol version handshake should reject an old executable with a clear
  "rebuild the OCR sidecar" error.
- The loopback fallback adds a local socket and handshake, so it is not used
  unless stdout framing fails testing.
