# Packaging

## Electron packaging (current)

`apps/fanyi/electron-builder.json5` configures electron-builder with
`appId: "fanyi"`, `asar: true`, output under `release/${version}`, and files
`dist` and `dist-electron`. It ships:

- **NSIS installer** for Windows x64 (`oneClick: false`, `perMachine: false`,
  `allowToChangeInstallationDirectory: true`,
  `deleteAppDataOnUninstall: false`), artifact
  `Fanyi-Windows-<version>-Setup.exe`.
- **DMG** for macOS and **AppImage** for Linux, with matching artifact names.
- **Extra resources** copied to the resources root: the OCR executable
  (`../python-ocr/dist/fanyi_ocr` or `fanyi_ocr.exe` depending on platform) and
  `public/cedict_ts.u8`. Both live outside `app.asar` so Python can read them
  and `fanyi_ocr` can be spawned.

The OCR executable is platform-specific; rebuild it on the OS you target
(`pnpm build:ocr`). Packaged OCR paths are resolved in
`src/main/services/ocr.ts`: development uses
`apps/python-ocr/dist/fanyi_ocr[.exe]` via `VITE_PUBLIC`, production uses
`process.resourcesPath`. CEDICT similarly comes from `apps/fanyi/public` in dev
and `process.resourcesPath` in production (`OCR_PUBLIC_PATH`/`PUBLIC_PATH`).
User data lives under the OS `userData` directory (`fanyi`; dev runs use
`fanyi-dev`, and `apps/python-ocr/scripts/dev.py` uses `apps/fanyi/data`). See
[architecture.md](./architecture.md) for the full dev vs prod path table.

Avoid running `pnpm build` casually: it builds the OCR executable and packages
the app via electron-builder, and it is slow. Package verification is manual;
see [testing/README.md](./testing/README.md).

## Tauri packaging (future work)

Tauri packaging is not implemented yet. The Stage 2 plan reserves `externalBin`
for the OCR sidecar and Tauri resources for CEDICT, with NSIS on Windows and
macOS deferred. Current status, decisions, and slice scope live in
[tauri-migration.md](./tauri-migration.md); do not duplicate packaging designs
here.
