# Python OCR sidecar

## Overview

`apps/python-ocr` is a Python 3.11 sidecar managed with `uv` and packaged with
PyInstaller into a single `fanyi_ocr[.exe]` executable. It uses PaddleOCR for
recognition (`app/engine.py`, `paddleocr==3.3.0`, `paddlepaddle==3.2.0`) and
`jieba` for Chinese word segmentation. Note: `apps/python-ocr/README.md` still
mentions `easyocr` (and torch); the current engine is PaddleOCR — trust the
code and `pyproject.toml` over that README.

## Protocol (fds 3/4/5, newline-delimited JSON)

Electron spawns the executable with extra stdio pipes:

- fd 3 (`AppFD.DATA_IN`) — commands from Electron to Python, one JSON object
  per line (`main.py`). In `ENV=development` mode Python reads `stdin` instead.
- fd 4 (`AppFD.DATA_OUT`) — results from Python to Electron
  (`app/ipc.py::write_and_send`). In development mode this is `stdout`.
- fd 5 (`AppFD.LOGS`) — JSON log lines (`app/logger.py`), which reassigns
  `sys.stdout` to the log stream in production.

Main-side commands go through `sendCommand` in `src/main/services/ocr.ts`;
the Python process replies through `write_and_send`. Payload shapes are
TypedDicts in `app/types.py` and must stay in sync with
`src/shared/types/ocr.ts`:

- Commands: `run_ocr` (`image_path`), `entry_change` (`type: add|remove`,
  `entry`), `exit`.
- Responses: `model_ready`, `ocr_result` (`data: { results, segmented_text }`),
  `error` (`message`).
- Logs: `{ type: debug|info|warn|error, message }`.

The required environment is `OCR_PUBLIC_PATH` (falling back to `PUBLIC_PATH`)
and `USER_DATA_PATH`; Electron also sets `PADDLE_PDX_DISABLE_MODEL_SOURCE_CHECK=1`.

## Lifecycle in Electron

`src/main/services/ocr.ts` owns the sidecar:

- Spawned at app startup (`initPythonOcr`), warmed 2 s after the window is
  created; requests made earlier wait for initialization.
- Statuses: `startup`, `available`, `unavailable`, `shutdown`, pushed to the
  renderer via `ocr-status-changed`.
- **Idle shutdown**: after `available` and 15 minutes with no in-flight
  requests, the process is stopped; the timer never fires while a request is
  active and is `unref`'d. The next request lazily restarts it.
- **Timeouts**: a request settles after 30 s (`OCR_REQUEST_TIMEOUT_MS`), and
  graceful shutdown waits 3 s before force-killing.
- **Process-tree kill**: on Windows `taskkill /pid <pid> /T /F`; on POSIX the
  child is spawned `detached` and the group is killed with `-pid` SIGKILL. This
  matters because the PyInstaller `--onefile` bootloader spawns the real OCR
  process as a child.
- **Quit**: Electron's `before-quit` prevents exit, sends `exit`, waits, then
  force-kills if needed before quitting.

Temp images are written to `<temp>/fanyi/ocr-image_<uuid>.png` before each
request and deleted on every settle path (result, error, timeout); deletion is
best-effort and tolerates `ENOENT` or a Windows file lock.

## Temp folder cleanup

On startup Python calls `handle_pyinstaller_folders()` in `app/utils.py`. It
marks the current `sys._MEIPASS` folder with a `fanyi` indicator file and
removes other `_MEI*` folders in the same parent that contain the indicator,
skipping the current folder. This cleans up leaks from previous PyInstaller
runs.

## Dictionary sync

Python builds its jieba word list from CEDICT plus local user dictionaries at
startup (`app/dictionary.py`). Because the process is long-lived, dictionary
mutations that change lookup words notify it via
`sendCommand({ action: 'entry_change', ... })`: `add` and `remove` update
Python's word counts and rewrite the jieba dictionary file; when a word count
actually changes, Python reloads jieba. See [dictionary.md](./dictionary.md).

## PyInstaller build

`pnpm --filter python-ocr build` runs `uv run scripts/package.py`, which invokes
`pyinstaller --name fanyi_ocr --onefile main.py --collect-data paddlex
--collect-binaries paddle`, copies metadata for required paddlex deps, and
supports `--nvidia` to include CUDA/cuDNN binaries. Output is
`apps/python-ocr/dist/fanyi_ocr[.exe]`. The executable is platform-specific;
rebuild on the OS you target. Root `pnpm dev` runs `build:conditional`, which
uses Windows `findstr` (see [development.md](./development.md)).

For the planned Tauri sidecar transport over stdin/stdout, see
[adr/0002-ocr-transport.md](./adr/0002-ocr-transport.md) and
[tauri-migration.md](./tauri-migration.md).
