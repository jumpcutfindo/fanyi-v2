import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { app, BrowserWindow } from 'electron';

// Keep this side-effect import first among the app modules: it must set the dev
// userData path before `electron-store` is constructed at import time.
import './utils/dev-user-data';

import { registerIpcHandlers } from '@main/ipc';
import {
  initDefaultDictionary,
  initLocalDictionaries,
} from '@main/services/dictionary';
import { registerDefaultKeybinds } from '@main/services/keybinds';
import { cleanUpPythonOcr, initPythonOcr } from '@main/services/ocr';
import {
  addPreferenceChangeListener,
  getPreferences,
} from '@main/services/preferences';
import { registerPresetKeybinds } from '@main/services/presets';
import { getBackgroundColor, getTitlebarStyle } from '@main/utils/styles';

const __dirname = path.dirname(fileURLToPath(import.meta.url));

// Give the window time to become interactive before the OCR model starts
// loading. `runOcr` waits for the process, so early requests are queued.
const OCR_WARMUP_DELAY_MS = 2000;

// The built directory structure
//
// ├─┬─┬ dist
// │ │ └── index.html
// │ │
// │ ├─┬ dist-electron
// │ │ ├── main.js
// │ │ └── preload.mjs
// │
process.env.APP_ROOT = path.join(__dirname, '..');

// 🚧 Use ['ENV_NAME'] avoid vite:define plugin - Vite@2.x
export const VITE_DEV_SERVER_URL = process.env['VITE_DEV_SERVER_URL'];
export const MAIN_DIST = path.join(process.env.APP_ROOT, 'dist-electron');
export const RENDERER_DIST = path.join(process.env.APP_ROOT, 'dist');

process.env.VITE_PUBLIC = VITE_DEV_SERVER_URL
  ? path.join(process.env.APP_ROOT, 'public')
  : RENDERER_DIST;

export let win: BrowserWindow | null;

async function createWindow() {
  const { isDarkMode } = await getPreferences();

  win = new BrowserWindow({
    icon: path.join(process.env.VITE_PUBLIC, 'images/icon.png'),
    webPreferences: {
      preload: path.join(__dirname, 'preload.mjs'),
    },
    width: 1024,
    height: 768,

    backgroundColor: getBackgroundColor(isDarkMode),
    titleBarStyle: 'hidden',
    titleBarOverlay: getTitlebarStyle(isDarkMode),
  });

  if (VITE_DEV_SERVER_URL) {
    win.loadURL(VITE_DEV_SERVER_URL);
  } else {
    // win.loadFile('dist/index.html')
    win.loadFile(path.join(RENDERER_DIST, 'index.html'));
  }
}

const hasSingleInstanceLock = app.requestSingleInstanceLock();

if (!hasSingleInstanceLock) {
  app.quit();
} else {
  // Focus the existing window when a second instance is launched.
  app.on('second-instance', () => {
    if (!win) {
      return;
    }

    if (win.isMinimized()) {
      win.restore();
    }

    win.show();
    win.focus();
  });

  // Quit when all windows are closed, except on macOS. There, it's common
  // for applications and their menu bar to stay active until the user quits
  // explicitly with Cmd + Q.
  app.on('window-all-closed', () => {
    if (process.platform !== 'darwin') {
      app.quit();
      win = null;
    }
  });

  app.on('activate', () => {
    // On OS X it's common to re-create a window in the app when the
    // dock icon is clicked and there are no other windows open.
    if (BrowserWindow.getAllWindows().length === 0) {
      createWindow();
    }
  });

  let isCleaningUp = false;

  app.on('before-quit', (event) => {
    if (isCleaningUp) {
      return;
    }

    // Defer quitting until the OCR process has been cleaned up. The second
    // quit attempt (after cleanup) goes through immediately.
    event.preventDefault();
    isCleaningUp = true;

    cleanUpPythonOcr().finally(() => {
      app.quit();
    });
  });

  app.whenReady().then(() => {
    registerIpcHandlers();

    // Register keybinds on app startup
    registerDefaultKeybinds();
    registerPresetKeybinds();

    // Dictionaries must be ready before lookups are performed.
    initDefaultDictionary();
    initLocalDictionaries();

    // Register change listener for dark mode
    addPreferenceChangeListener((preferences) => {
      if (!win || !preferences) {
        return;
      }

      if (process.platform !== 'darwin') {
        win.setTitleBarOverlay(getTitlebarStyle(preferences.isDarkMode));
      }
    });

    createWindow();

    // Warm up OCR after the window is usable instead of blocking startup.
    setTimeout(() => {
      initPythonOcr();
    }, OCR_WARMUP_DELAY_MS);
  });
}
