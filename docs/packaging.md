# Packaging

## Tauri Windows installer (NSIS)

Build from the repository root after `pnpm install` and one provisioning run
of `pnpm setup:rust` (or let `pnpm build` provision first; see
[ADR 0005](./adr/0005-native-ocr.md) for native OCR inputs):

```sh
pnpm tauri build
# or: pnpm build (runs setup:rust first)
```

Build output lands under `src/tauri/target/release/`: `fanyi.exe`, the NSIS
installer at `bundle/nsis/Fanyi_<version>_x64-setup.exe` (version from
`src/tauri/tauri.conf.json`), and generated NSIS sources for inspection under
`nsis/x64/`.

`src/tauri/tauri.conf.json` is the source of truth for bundle configuration.
Operationally:

- Only the Windows NSIS target is configured; there is no MSI target and no
  `externalBin` (OCR runs in-process).
- The installer is current-user (`installMode: "currentUser"`): no admin
  rights, installs to `%LOCALAPPDATA%\Fanyi`, writes an `HKCU` uninstall entry,
  and creates a Start Menu shortcut plus an optional desktop shortcut.
  Interactive pages are Welcome, maintenance/reinstall when an existing
  install is detected, install directory picker, progress, and Finish (run
  app / desktop shortcut). `/D=<directory>` overrides the install directory;
  `/S` runs silently for automation.
- WebView2 is an OS-provided evergreen runtime and is not bundled. The
  installer uses `downloadBootstrapper` with `silent: true`: when the runtime
  is missing it downloads and silently runs Microsoft's bootstrapper, keeping
  the installer small while requiring network access on first install without
  WebView2. `embedBootstrapper` adds about 1.8 MB and still needs internet;
  `offlineInstaller` adds about 127 MB for offline installation.
  `minimumWebview2Version` is not set.
- Installer and uninstaller icons use the Fanyi artwork in `src/tauri/icons/`.
- Uninstall removes the install directory, shortcuts, and the `HKCU`
  uninstall entry, and preserves production app data by default. The
  uninstall confirmation page has an unchecked "Delete the application data"
  checkbox; checking it (or passing `/DELETEAPPDATA`) removes the app data
  directories too. Reinstall/update detects the existing `HKCU` uninstall
  entry and keeps app data. App data locations are in
  [architecture.md](./architecture.md#data-and-paths).

## Resources

Runtime resources are mapped explicitly in `src/tauri/tauri.conf.json` and
resolved in production from Tauri's `resource_dir()` (on Windows, the
directory containing the executable). The shipped set is CEDICT, the
third-party notices and licenses, and the three PP-OCRv6 small model/charset
files. Model `README.md`, `SHA256SUMS`, and source metadata stay tracked in the
repository but are not bundled; model payloads are gitignored and provisioned
by `scripts/provision-rust.mjs` with pinned SHA-256 verification. Dev and
production resolution details belong to [ADR 0003](./adr/0003-dictionary-in-rust.md)
and [ADR 0005](./adr/0005-native-ocr.md).

## Third-party notices and licenses

Tracked files under `src/tauri/resources/` ship at the install root:

- `THIRD-PARTY-NOTICES.md` covers the native runtime components: `ocr-rs`
  2.4.1, MNN prebuilt, PaddleOCR PP-OCRv6 small models/charset (all
  Apache-2.0), and `jieba-rs` 0.12.1, `pinyin_pro` 3.29.4, `frizbee` 0.13.0,
  `tauri-plugin-log` 2.10.2, and `log` 0.4.35 (all MIT).
- `licenses/LICENSE-APACHE-2.0.txt` contains the Apache-2.0 license text.
- `licenses/LICENSE-MIT-jieba-rs.txt`, `LICENSE-MIT-pinyin_pro.txt`,
  `LICENSE-MIT-frizbee.txt`, `LICENSE-MIT-tauri-plugin-log.txt`, and
  `LICENSE-MIT-log.txt` contain the MIT license texts and copyright notices.

Update the notice table and license files when adding a runtime dependency;
keep the source metadata tracked and model payloads provisioned.

## Size snapshot (Windows x64 release)

Measured from the `2.0.1` NSIS build on 2027-01-02:

| Artifact/resource | Size |
| --- | ---: |
| `Fanyi_2.0.1_x64-setup.exe` | 27,259,348 bytes (26.00 MiB) |
| `fanyi.exe` | 34,534,912 bytes (32.93 MiB) |
| Installed payload (exe + resources + notices) | 59,851,444 bytes (57.08 MiB) |
| `cedict_ts.u8` | 9,610,302 bytes (9.17 MiB) |
| PP-OCRv6 small det / rec / charset | 4,965,224 / 10,646,760 / 74,947 bytes (14.96 MiB total) |
| Notices and license files | 19,299 bytes |

The installer uses LZMA compression and the binary statically links MNN.
WebView2 is supplied by the OS, not bundled.

## Verification

The automated gate does not exercise packaging or a packaged real OCR run.
Verify manually when changing packaging, shipped resources, or the installer:

- List the installer payload with `7z l <installer>` and confirm it contains
  the runtime resources mapped in `src/tauri/tauri.conf.json`, with no
  `README.md`, `SHA256SUMS`, external OCR binary, or `externalBin`.
- Inspect `target/release/nsis/x64/installer.nsi` for current-user install
  mode, the `downloadBootstrapper` webview mode, and the uninstall
  `$APPDATA\${BUNDLEID}` / `$LOCALAPPDATA\${BUNDLEID}` behavior behind the
  delete-app-data choice.
- For a packaged smoke without touching production app data or an existing
  Fanyi install, build a temporary variant with `--config` overriding
  `productName` and `identifier` (for example `Fanyi Smoke` and
  `fanyi-s2-10-smoke`), install silently with `/S`, and launch it. Confirm the
  Dictionaries page shows `Default (CEDICT)` with `117392 words`, search `你好`
  returns `hello; hi`, OCR on the safe Chinese fixture returns words and
  dictionary translations, local dictionaries write under the smoke data
  directory, and a local entry such as `你好世界` (`hello world`, `greeting`)
  survives CRUD and appears in OCR segmentation/translations. Confirm no
  external OCR process appears, a second launch focuses the existing window,
  closing the window quits cleanly, preferences/presets persist under the
  smoke data directory, production `%APPDATA%/fanyi` and
  `%LOCALAPPDATA%\Fanyi` are unchanged, and silent uninstall removes the
  install directory, shortcuts, and registry entry while preserving smoke app
  data. Do not install the real package over an existing production Fanyi
  install unless intentionally validating the cutover.
- A 2027-01-01 smoke of the isolated variant confirmed the flow above,
  including legacy unversioned preferences/presets and local dictionary
  migration to `schemaVersion: 1` with legacy keybind canonicalization to
  `Control+Shift+A`.

## macOS (deferred)

macOS packaging is not configured yet: `bundle.targets` only builds Windows
NSIS. Follow-up work covers the `.app`/DMG bundle, resource resolution under
`Contents/Resources`, code signing and notarization, hardened runtime, and the
TCC screen-recording permission flow. Linux bundling is also not configured.
