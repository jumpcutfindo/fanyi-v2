# Architecture

Fanyi is a desktop app that translates on-screen Chinese text to English. It is
a pnpm monorepo with two apps:

- `apps/fanyi` — Electron + React 19 + TypeScript + Vite.
- `apps/python-ocr` — Python 3.11 OCR subprocess (`PaddleOCR` + `jieba`),
  managed with `uv` and packaged with PyInstaller into `fanyi_ocr`.

## Processes and layout

`apps/fanyi` is split by process:

- `src/main` — Electron main process. Entry is `main.ts`; it acquires the
  single-instance lock, creates the `BrowserWindow` (1024×768, hidden titlebar
  with native overlay), registers IPC handlers, keybinds, preferences, presets,
  and dictionaries, and warms the OCR process after a 2 s delay. Services live
  in `src/main/services` (`ocr.ts`, `dictionary.ts`, `screenshot.ts`,
  `keybinds.ts`, `preferences.ts`, `presets.ts`), with helpers in
  `src/main/utils` (`dev-user-data.ts`, `styles.ts`), logging in `logger.ts`,
  and the generic `ipcRenderer` plus typed `window.api` bridge in `preload.ts`.
- `src/renderer` — React UI (shadcn "new-york" components, Tailwind 4),
  TanStack Query hooks under `features/<feature>/queries`, Zustand stores in
  `stores/`, and the Tauri facade in `lib/tauri-api.ts`.
- `src/shared` — types, zod schemas, and query helpers used by both main and
  renderer.
- `src-tauri` — Tauri 2 scaffold hosted beside Electron during the Stage 2
  strangler migration. It points at the same React renderer through
  `vite.tauri.config.ts` (renderer only, no Electron plugins or Node
  polyfills) and installs a Tauri-backed `window.api` facade from
  `src/renderer/lib/tauri-api.ts` when `__TAURI_INTERNALS__` is present.
  Electron remains the shippable host. Details live in
  [tauri-migration.md](./tauri-migration.md).

The Python sidecar has its own layout: `main.py` reads commands, `app/ipc.py`
writes results, `app/logger.py` writes logs, `app/types.py` holds TypedDict
payloads, `app/processor.py` dispatches actions, `app/engine.py` runs PaddleOCR
and jieba, `app/dictionary.py` builds jieba's word list, and `app/utils.py`
cleans up leaked `_MEI*` folders. See [ocr.md](./ocr.md).

## IPC and data flow

Renderer calls go through `window.api` (exposed by `contextBridge`) into
`ipcMain.handle` channels registered in `src/main/ipc.ts`. Events flow back via
`webContents.send`; for example `ocr-status-changed` pushes OCR status and
`trigger-screenshot-with-preset` delivers a hotkey screenshot.

Add an IPC call end to end:

1. Handler in `src/main/ipc.ts`.
2. Typed wrapper on `window.api` in `src/main/preload.ts`.
3. Shared types in `src/shared/types/*`.
4. A React Query hook in the renderer (see [development.md](./development.md)
   for conventions).

The main process spawns the packaged OCR executable and talks to it over extra
stdio pipes (fds 3/4, logs on 5) using newline-delimited JSON. Main-side
commands go through `sendCommand` in `src/main/services/ocr.ts`; the Python
process replies through `write_and_send` in `app/ipc.py`. Full protocol and
lifecycle details are in [ocr.md](./ocr.md).

The screenshot flow captures via `desktopCapturer.getSources` at a 2560×1440
thumbnail (serialized behind a queue), crops to the preset rectangle, and hands
the PNG to the renderer. Keyboard shortcuts are registered with Electron's
`globalShortcut` and routed through `keybinds.ts` and `presets.ts`.

## Services and persistence

- Preferences and presets use `electron-store` (`preferences.json` with
  `watch: true`, and `presets.json`).
- User dictionaries are JSON files under `userData/dictionaries`, validated
  with zod. See [dictionary.md](./dictionary.md).
- Logging uses `electron-log/main`, with an `OCR` scope for sidecar logs.

## Dev vs production paths

| Need | Development | Packaged |
| --- | --- | --- |
| Renderer | Vite dev server (`VITE_DEV_SERVER_URL`) | `dist/index.html` |
| OCR executable | `apps/python-ocr/dist/fanyi_ocr[.exe]` | `process.resourcesPath/fanyi_ocr[.exe]` |
| CEDICT and public assets | `apps/fanyi/public` via `process.env.VITE_PUBLIC` | `process.resourcesPath` (outside `app.asar`) |
| User data | OS app data `fanyi-dev` (Electron dev runs) | OS app data `fanyi` |
| Python dev data (`scripts/dev.py`) | `apps/fanyi/data` | n/a |

`src/main/utils/dev-user-data.ts` switches `userData` to the sibling
`fanyi-dev` directory when `VITE_DEV_SERVER_URL` is set, and must stay the first
app import before `electron-store` constructs stores. The OCR executable is
platform-specific; see [packaging.md](./packaging.md) for packaging layout.
