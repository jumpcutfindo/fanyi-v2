# Packaging

## Tauri Windows installer (NSIS)

Build from the repository root after `pnpm install` and one provisioning run
of `pnpm setup:rust` (or let `pnpm check:rust` / `pnpm build` provision):

```sh
pnpm --filter fanyi tauri build
# or: pnpm build (runs setup:rust first)
```

The version comes from `apps/fanyi/src-tauri/tauri.conf.json`; the current
`2.0.1` build produces:

- `apps/fanyi/src-tauri/target/release/bundle/nsis/Fanyi_2.0.1_x64-setup.exe`
- `apps/fanyi/src-tauri/target/release/fanyi.exe`
- NSIS sources for inspection under
  `apps/fanyi/src-tauri/target/release/nsis/x64/` (`installer.nsi`).

`tauri.conf.json` configures:

- `bundle.targets: ["nsis"]`; there is no MSI target and no `externalBin`.
  OCR runs in-process and needs no external OCR binary.
- `bundle.windows.nsis.installMode: "currentUser"`: installs without admin to
  `%LOCALAPPDATA%\Fanyi`, writes an `HKCU` uninstall entry, and creates a
  Start Menu shortcut plus an optional desktop shortcut. Interactive pages are
  Welcome, maintenance/reinstall when an existing install is detected, install
  directory picker, install progress, and Finish (run app / desktop shortcut).
  `/D=<directory>` overrides the install directory; `/S` runs silently for
  automation.
- Installer and uninstaller icon are `icons/icon.ico`; the icon set in
  `apps/fanyi/src-tauri/icons/` uses the Fanyi artwork.
- `bundle.windows.webviewInstallMode` is
  `{ "type": "downloadBootstrapper", "silent": true }`. WebView2 is an
  OS-provided evergreen runtime and is not bundled. When the runtime is
  missing, the installer downloads and silently runs Microsoft's bootstrapper
  from the network. This keeps the installer small; first install without
  WebView2 needs internet access. `embedBootstrapper` adds about 1.8 MB and
  still needs internet, while `offlineInstaller` adds about 127 MB for
  offline installation. `minimumWebview2Version` is not set.
- User data is stored under `%APPDATA%\fanyi` in production and
  `%APPDATA%\fanyi-dev` in dev (identifier `fanyi`). Uninstall removes the
  install directory, shortcuts, and the `HKCU` uninstall entry, and preserves
  `%APPDATA%\fanyi` and `%LOCALAPPDATA%\fanyi` by default. The uninstall
  confirmation page includes an unchecked "Delete the application data"
  checkbox; checking it (or passing `/DELETEAPPDATA`) removes both directories.
  Reinstall/update detects the existing `HKCU` uninstall entry and keeps app
  data.

## Resources

Resources are mapped explicitly in `apps/fanyi/src-tauri/tauri.conf.json`.
Production code resolves them from Tauri's `resource_dir()`, which on Windows
is the directory containing the executable.

| Source under `apps/fanyi/` | Installed path |
| --- | --- |
| `public/cedict_ts.u8` (mapped from `../public/cedict_ts.u8`) | `cedict_ts.u8` |
| `src-tauri/resources/THIRD-PARTY-NOTICES.md` | `THIRD-PARTY-NOTICES.md` |
| `src-tauri/resources/licenses/*` | `licenses/*` |
| `src-tauri/resources/ocr/v6-small/PP-OCRv6_small_det.mnn` | `ocr/v6-small/PP-OCRv6_small_det.mnn` |
| `src-tauri/resources/ocr/v6-small/PP-OCRv6_small_rec.mnn` | `ocr/v6-small/PP-OCRv6_small_rec.mnn` |
| `src-tauri/resources/ocr/v6-small/ppocr_keys_v6_small.txt` | `ocr/v6-small/ppocr_keys_v6_small.txt` |

Installed runtime layout:

```text
%LOCALAPPDATA%\Fanyi\
  fanyi.exe
  cedict_ts.u8
  THIRD-PARTY-NOTICES.md
  licenses\
    LICENSE-APACHE-2.0.txt
    LICENSE-MIT-jieba-rs.txt
    LICENSE-MIT-pinyin_pro.txt
    LICENSE-MIT-frizbee.txt
  ocr\v6-small\
    PP-OCRv6_small_det.mnn
    PP-OCRv6_small_rec.mnn
    ppocr_keys_v6_small.txt
  uninstall.exe
```

`resources/ocr/v6-small/README.md`, `SHA256SUMS`, and the source license
metadata stay tracked in the repository but are not bundled. Model payloads
are gitignored and provisioned by `scripts/provision-rust.mjs` with pinned
SHA-256 verification.

Dev and production resolution:

- CEDICT: dev reads `apps/fanyi/public/cedict_ts.u8`; production reads
  `resource_dir()/cedict_ts.u8`.
- OCR: dev reads `apps/fanyi/src-tauri/resources`; production reads
  `resource_dir()/ocr/v6-small/` through the model profile.
- User data: dev uses the isolated `<data_dir>/fanyi-dev`; production uses
  Tauri's `app_data_dir()` (`%APPDATA%\fanyi` on Windows).
- Local dictionaries: `<app_data_dir>\dictionaries\<id>.json`.

## Third-party notices and licenses

Tracked files under `apps/fanyi/src-tauri/resources/` are shipped at the
install root:

- `THIRD-PARTY-NOTICES.md` covers the native runtime components: `ocr-rs`
  2.4.1, MNN prebuilt, PaddleOCR PP-OCRv6 small models/charset (all
  Apache-2.0), and `jieba-rs` 0.12.1, `pinyin_pro` 3.29.4, and `frizbee`
  0.13.0 (all MIT).
- `licenses/LICENSE-APACHE-2.0.txt` contains the Apache-2.0 license text.
- `licenses/LICENSE-MIT-jieba-rs.txt`, `LICENSE-MIT-pinyin_pro.txt`, and
  `LICENSE-MIT-frizbee.txt` contain the MIT license texts and copyright
  notices.

Update the notice table and license files when adding a runtime dependency;
keep the source metadata tracked and model payloads provisioned.

## Size snapshot (Windows x64 release)

Measured from the `2.0.1` NSIS build on 2027-01-01:

| Artifact/resource | Size |
| --- | ---: |
| `Fanyi_2.0.1_x64-setup.exe` | 27,273,676 bytes (26.01 MiB) |
| `fanyi.exe` | 34,358,784 bytes (32.77 MiB) |
| Installed payload (exe + resources + notices) | 59,672,642 bytes (56.91 MiB) |
| `cedict_ts.u8` | 9,610,302 bytes (9.17 MiB) |
| PP-OCRv6 small det / rec / charset | 4,965,224 / 10,646,760 / 74,947 bytes (14.96 MiB total) |
| Notices and license files | 16,625 bytes |

The installer uses LZMA compression and the binary statically links MNN.
WebView2 is supplied by the OS, not bundled.

## Verification

- List the installer payload with `7z l <installer>` and confirm the runtime
  tree above, with no `README.md`, `SHA256SUMS`, external OCR binary, or
  `externalBin`.
- Inspect `target/release/nsis/x64/installer.nsi` for `INSTALLMODE
  "currentUser"`, `INSTALLWEBVIEW2MODE "downloadBootstrapper"`, and the
  uninstall `$APPDATA\${BUNDLEID}` / `$LOCALAPPDATA\${BUNDLEID}` behavior
  behind the delete-app-data choice.
- For a packaged smoke without touching production `%APPDATA%\fanyi` or an
  existing Fanyi install, build a temporary variant with `--config` overriding
  `productName` and `identifier` (for example `Fanyi Smoke 210` and
  `fanyi-s2-10-smoke`), install silently with `/S`, launch it, verify CEDICT
  and OCR, then uninstall it. Do not install the real package over production
  data for this check.
- A 2027-01-01 smoke of that isolated variant confirmed: installed per-user
  under `%LOCALAPPDATA%\Fanyi Smoke 210`; the Dictionaries page showed
  `Default (CEDICT)` with `117392 words`, searching `你好` returned
  `hello; hi`, and a local dictionary entry `你好世界` (`hello world`,
  `greeting`) survived CRUD and appeared in OCR segmentation and translations;
  the safe Chinese fixture recognized 3 lines / 10 default words (`9 words`
  once `你好世界` was joined as a local word); a preset add/update and
  preference change persisted under `%APPDATA%\fanyi-s2-10-smoke`; no external
  OCR process appeared (only the app and WebView2 processes); a second launch
  exited while focusing the existing window; closing the window quit cleanly;
  silent uninstall removed the install directory, shortcuts, and registry
  entry while preserving the smoke app data; production `%APPDATA%\fanyi` and
  `%LOCALAPPDATA%\Fanyi` hashes were unchanged. Re-seeding the isolated smoke
  profile with unversioned legacy preferences/presets and a compatible local
  dictionary migrated them to `schemaVersion: 1`, canonicalized the legacy
  keybind to `Control+Shift+A`, and loaded the local dictionary definitions.

## macOS (deferred)

macOS packaging is not configured yet: `bundle.targets` only builds Windows
NSIS. Follow-up work covers the `.app`/DMG bundle, resource resolution under
`Contents/Resources`, code signing and notarization, hardened runtime, and the
TCC screen-recording permission flow. Linux bundling is also not configured.
