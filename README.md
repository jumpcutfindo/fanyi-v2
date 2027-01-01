<img width="192" height="192" alt="logo@3x" src="https://github.com/user-attachments/assets/ce65c8f7-d5e7-456b-98ec-2db930049440" />

# Fanyi

Fanyi is a Chinese to English focused language reading application meant to provide a way for users to translate on-screen content from Chinese to English. This is version 2 of the application, which builds on the original functionalities of v1.

The app is built with **Tauri 2** (Rust core) and **React 19 + TypeScript + Vite**. Native OCR runs in-process in Rust with `ocr-rs` + MNN and the bundled PP-OCRv6 small models, while CEDICT lookup, local dictionaries, fuzzy search, and dictionary-aware segmentation run in the same Rust core.

<img width="1624" height="1056" alt="Image" src="https://github.com/user-attachments/assets/06e24de1-1fd6-495a-865a-0496ac4dd584" />

## Features

- Create and manage presets with hotkeys to easily select relevant regions of the screen to translate
- Translate Chinese to English with in-built OCR and dictionary
- Tab-based system to easily navigate through multiple translations
- Link to external dictionaries for further learning
- Provide custom dictionaries to cater to different learning contexts

## Usage

Refer to the [Releases](https://github.com/jumpcutfindo/fanyi-v2/releases) page for downloadable versions of the application for both Windows and MacOS.

- OCR and dictionary processing run inside the app; there is no separate OCR runtime to download or manage.
- For a better experience, create presets to reduce the size of the area you're attempting to translate. Larger areas will take longer to process.

### Dictionaries

For more information on dictionaries and available custom dictionaries, see the [Dictionaries](https://github.com/jumpcutfindo/fanyi-v2/wiki/Dictionaries) page in the wiki.

- See [Dictionaries > Custom dictionaries](https://github.com/jumpcutfindo/fanyi-v2/wiki/Dictionaries#custom-dictionaries) for some dictionaries that I have created that are compatible with Fanyi

## Setting Up the Project

Prerequisites:

- Node.js 24.22.3 (see `.nvmrc`).
- pnpm 12.23.0 (see `packageManager` in `package.json`).
- Rust 1.100.1 with the Tauri prerequisites for your OS (see [docs/development.md](docs/development.md)).
- Native OCR build inputs are provisioned by `pnpm setup:rust`; the first run needs network access once for the pinned MNN, `libclang` (Windows), and PP-OCRv6 small model files.

To set up the project:

1. Clone this repository.
2. Run `pnpm install` in the main folder.
3. Run `pnpm setup:rust` to provision the native OCR build inputs and models.
4. Start the app with `pnpm dev`.

Build the Windows NSIS installer with `pnpm build` (see [docs/packaging.md](docs/packaging.md)).

## Developer Notes

### Profiling React

The typical way of installing the React DevTools extension doesn't work for this application. Instead, use [react-devtools](https://www.npmjs.com/package/react-devtools) as a standalone application.

To profile the application:

1. Install this development tool with npm.
2. Start the application with `npx react-devtools`.
3. Refresh Fanyi, and the profiler should hook onto it for profiling.

### Building on MacOS

macOS packaging is not configured yet; the Windows NSIS installer is the active packaging target. See [docs/packaging.md](docs/packaging.md) for the deferred macOS items.

## Third-Party Notices

Third-party component attribution and license notices are in
[`apps/fanyi/src-tauri/resources/THIRD-PARTY-NOTICES.md`](apps/fanyi/src-tauri/resources/THIRD-PARTY-NOTICES.md).
