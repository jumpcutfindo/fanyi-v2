import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

import {
  CreateDictionaryEntryPayload,
  CreateDictionaryEntryResult,
  CreateDictionaryPayload,
  DictionaryEntry,
  DictionaryMinimal,
  UpdateDictionaryEntryPayload,
  UpdateDictionaryEntryResult,
  UpdateDictionaryPayload,
} from '@shared/types/dictionary';
import { OcrResponse, OcrStatus } from '@shared/types/ocr';
import { UserPreferences } from '@shared/types/preferences';
import {
  CustomScreenshotPreset,
  ScreenshotSource,
  TriggerScreenshotWithPresetPayload,
} from '@shared/types/screenshot';

/**
 * Detect the Tauri host without relying on build-time flags. Electron has no
 * `__TAURI_INTERNALS__`, so the preload's `window.api` stays in place there.
 */
export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

type SerializedDictionaryMinimal = Omit<
  DictionaryMinimal,
  'createdOn' | 'modifiedOn'
> & {
  createdOn: string;
  modifiedOn: string;
};

function reviveDictionaryMinimal(
  dictionary: SerializedDictionaryMinimal
): DictionaryMinimal {
  return {
    ...dictionary,
    createdOn: new Date(dictionary.createdOn),
    modifiedOn: new Date(dictionary.modifiedOn),
  };
}

function subscribeToEvent<T>(
  eventName: string,
  listener: (payload: T) => void
): () => void {
  let unlisten: UnlistenFn | undefined;
  let disposed = false;

  void listen<T>(eventName, (event) => {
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
      invoke<ArrayBuffer>('take_screenshot_with_options', {
        options: preset.options,
      }),
    getScreenshotSources: () =>
      invoke<ScreenshotSource[]>('get_screenshot_sources'),
    addScreenshotPreset: (preset) =>
      invoke<CustomScreenshotPreset>('add_screenshot_preset', { preset }),
    updateScreenshotPreset: (preset) =>
      invoke<void>('update_screenshot_preset', { preset }),
    deleteScreenshotPreset: (id) =>
      invoke<void>('delete_screenshot_preset', { id }),

    getOcrStatus: () => invoke<OcrStatus>('get_ocr_status'),
    onOcrStatusChanged: (listener) =>
      subscribeToEvent<OcrStatus>('ocr-status-changed', listener),
    performOcrWithScreenshot: (buffer) => {
      const bytes = new Uint8Array(
        buffer.buffer,
        buffer.byteOffset,
        buffer.byteLength
      );
      return invoke<OcrResponse>('perform_ocr_with_screenshot', bytes);
    },

    getUsedKeybinds: () => invoke<string[]>('get_used_keybinds'),
    enableKeybinds: () => invoke<void>('enable_keybinds'),
    disableKeybinds: () => invoke<void>('disable_keybinds'),
    onTriggerScreenshotWithPreset: (listener) =>
      subscribeToEvent<TriggerScreenshotWithPresetPayload>(
        'trigger-screenshot-with-preset',
        listener
      ),
    takeTriggeredScreenshot: (token) =>
      invoke<ArrayBuffer>('take_triggered_screenshot', { token }),

    getDictionaryEntryOfWord: (word) =>
      invoke<DictionaryEntry | null>('get_dictionary_entry_of_word', { word }),
    createDictionaryEntry: (
      dictionaryId: string,
      entry: CreateDictionaryEntryPayload
    ) =>
      invoke<CreateDictionaryEntryResult>('create_dictionary_entry', {
        dictionaryId,
        entry,
      }),
    deleteDictionaryEntry: (dictionaryId: string, entryId: string) =>
      invoke<void>('delete_dictionary_entry', { dictionaryId, entryId }),
    updateDictionaryEntry: (
      dictionaryId: string,
      entryId: string,
      payload: UpdateDictionaryEntryPayload
    ) =>
      invoke<UpdateDictionaryEntryResult>('update_dictionary_entry', {
        dictionaryId,
        entryId,
        payload,
      }),
    getDictionaries: async () => {
      const dictionaries =
        await invoke<SerializedDictionaryMinimal[]>('get_dictionaries');
      return dictionaries.map(reviveDictionaryMinimal);
    },
    searchDictionaries: (queryString, options) =>
      invoke<DictionaryEntry[]>('search_dictionaries', {
        queryString,
        options,
      }),
    createDictionary: async (dictionary: CreateDictionaryPayload) =>
      reviveDictionaryMinimal(
        await invoke<SerializedDictionaryMinimal>('create_dictionary', {
          dictionary,
        })
      ),
    deleteDictionary: (id: string) => invoke<void>('delete_dictionary', { id }),
    updateDictionary: async (dictionary: UpdateDictionaryPayload) =>
      reviveDictionaryMinimal(
        await invoke<SerializedDictionaryMinimal>('update_dictionary', {
          dictionary,
        })
      ),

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
