import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import { OcrStatus } from '@shared/types/ocr';
import { UserPreferences } from '@shared/types/preferences';
import {
  CustomScreenshotPreset,
  ScreenshotSource,
} from '@shared/types/screenshot';

/**
 * Detect the Tauri host without relying on build-time flags. Electron has no
 * `__TAURI_INTERNALS__`, so the preload's `window.api` stays in place there.
 */
export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

function notPorted<T>(method: string): Promise<T> {
  return Promise.reject(new Error(`${method} is not ported to Tauri yet`));
}

/**
 * Build the `window.api` replacement for the Tauri host. Only the methods the
 * renderer needs to boot are real; everything else rejects until its Stage 2
 * slice ports it, so missing data never looks like working data.
 */
export function createTauriApi(): Window['api'] {
  return {
    getAppVersion: () => invoke<string>('get_app_version'),
    getSystemOs: () => invoke<string>('get_system_os'),

    getPreferences: () => invoke<UserPreferences>('get_preferences'),
    setPreference: (key, value) =>
      invoke<void>('set_preference', { key, value }),

    getScreenshotPresets: () =>
      invoke<CustomScreenshotPreset[]>('get_screenshot_presets'),
    getScreenshotWithPreset: (preset) =>
      invoke<ArrayBuffer>('take_screenshot_with_preset', { preset }),
    getScreenshotSources: () =>
      invoke<ScreenshotSource[]>('get_screenshot_sources'),
    addScreenshotPreset: (preset) =>
      invoke<void>('add_screenshot_preset', { preset }),
    updateScreenshotPreset: (preset) =>
      invoke<void>('update_screenshot_preset', { preset }),
    deleteScreenshotPreset: (id) =>
      invoke<void>('delete_screenshot_preset', { id }),

    getOcrStatus: () => invoke<OcrStatus>('get_ocr_status'),
    onOcrStatusChanged: (listener) => {
      let unlisten: UnlistenFn | undefined;
      let disposed = false;

      void listen<OcrStatus>('ocr-status-changed', (event) => {
        listener(event.payload);
      }).then((stopListening) => {
        if (disposed) {
          stopListening();
        } else {
          unlisten = stopListening;
        }
      });

      return () => {
        disposed = true;
        unlisten?.();
      };
    },
    performOcrWithScreenshot: () => notPorted('performOcrWithScreenshot'),

    getUsedKeybinds: () => Promise.resolve([]),
    enableKeybinds: () => notPorted('enableKeybinds'),
    disableKeybinds: () => notPorted('disableKeybinds'),

    getDictionaryEntryOfWord: () => notPorted('getDictionaryEntryOfWord'),
    createDictionaryEntry: () => notPorted('createDictionaryEntry'),
    deleteDictionaryEntry: () => notPorted('deleteDictionaryEntry'),
    updateDictionaryEntry: () => notPorted('updateDictionaryEntry'),
    getDictionaries: () => Promise.resolve([]),
    searchDictionaries: () => notPorted('searchDictionaries'),
    createDictionary: () => notPorted('createDictionary'),
    deleteDictionary: () => notPorted('deleteDictionary'),
    updateDictionary: () => notPorted('updateDictionary'),

    openExternalLink: (url) => invoke<void>('open_external_link', { url }),
  };
}

/** Install the Tauri facade before React renders; Electron is left untouched. */
export function installTauriApi(): void {
  if (!isTauriRuntime()) {
    return;
  }

  window.api = createTauriApi();
}
