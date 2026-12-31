import { contextBridge, ipcRenderer, type IpcRendererEvent } from 'electron';

import {
  CreateDictionaryEntryPayload,
  CreateDictionaryPayload,
  DictionaryEntry,
  DictionarySearchOptions,
  UpdateDictionaryEntryPayload,
  UpdateDictionaryPayload,
} from '@shared/types/dictionary';
import { OcrResponse, OcrStatus } from '@shared/types/ocr';
import { UserPreferences } from '@shared/types/preferences';
import {
  AddScreenshotPresetPayload,
  CustomScreenshotPreset,
  ScreenshotSource,
  TriggerScreenshotWithPresetPayload,
} from '@shared/types/screenshot';

type TriggeredScreenshotBytes = Buffer | Uint8Array | ArrayBuffer;

const pendingTriggeredScreenshots = new Map<string, TriggeredScreenshotBytes>();
let triggeredScreenshotSequence = 0;

function createTriggeredScreenshotToken(): string {
  triggeredScreenshotSequence += 1;
  return `triggered-${Date.now()}-${triggeredScreenshotSequence}`;
}

contextBridge.exposeInMainWorld('ipcRenderer', {
  on: (...args: Parameters<typeof ipcRenderer.on>) => {
    const [channel, listener] = args;
    return ipcRenderer.on(channel, (event, ...args) =>
      listener(event, ...args)
    );
  },
  off: (...args: Parameters<typeof ipcRenderer.off>) => {
    const [channel, ...omit] = args;
    return ipcRenderer.off(channel, ...omit);
  },
  send: (...args: Parameters<typeof ipcRenderer.send>) => {
    const [channel, ...omit] = args;
    return ipcRenderer.send(channel, ...omit);
  },
  invoke: (...args: Parameters<typeof ipcRenderer.invoke>) => {
    const [channel, ...omit] = args;
    return ipcRenderer.invoke(channel, ...omit);
  },
  removeAllListeners: (
    ...args: Parameters<typeof ipcRenderer.removeAllListeners>
  ) => {
    const [channel, ...omit] = args;
    return ipcRenderer.removeAllListeners(channel, ...omit);
  },
});

contextBridge.exposeInMainWorld('api', {
  getScreenshotWithPreset: (preset: CustomScreenshotPreset): Promise<Buffer> =>
    ipcRenderer.invoke('take-screenshot-with-preset', preset),
  getScreenshotSources: (): Promise<ScreenshotSource[]> =>
    ipcRenderer.invoke('get-screenshot-sources'),

  addScreenshotPreset: (
    preset: AddScreenshotPresetPayload
  ): Promise<CustomScreenshotPreset> =>
    ipcRenderer.invoke('add-screenshot-preset', preset),
  getScreenshotPresets: (): Promise<CustomScreenshotPreset[]> =>
    ipcRenderer.invoke('get-screenshot-presets'),
  updateScreenshotPreset: (preset: CustomScreenshotPreset): Promise<void> =>
    ipcRenderer.invoke('update-screenshot-preset', preset),
  deleteScreenshotPreset: (id: string): Promise<void> =>
    ipcRenderer.invoke('delete-screenshot-preset', id),

  getUsedKeybinds: () => ipcRenderer.invoke('get-used-keybinds'),
  enableKeybinds: () => ipcRenderer.invoke('enable-keybinds'),
  disableKeybinds: () => ipcRenderer.invoke('disable-keybinds'),
  onTriggerScreenshotWithPreset: (
    listener: (payload: TriggerScreenshotWithPresetPayload) => void
  ) => {
    const handler = (
      _event: IpcRendererEvent,
      presetId: string,
      buffer: TriggeredScreenshotBytes
    ) => {
      const token = createTriggeredScreenshotToken();
      pendingTriggeredScreenshots.set(token, buffer);
      listener({ presetId, token });
    };
    ipcRenderer.on('trigger-screenshot-with-preset', handler);

    return () => {
      ipcRenderer.removeListener('trigger-screenshot-with-preset', handler);
    };
  },
  takeTriggeredScreenshot: async (token: string) => {
    const screenshot = pendingTriggeredScreenshots.get(token);
    pendingTriggeredScreenshots.delete(token);
    if (!screenshot) {
      throw new Error(
        'triggered screenshot was not found or expired; trigger the preset again'
      );
    }
    return screenshot;
  },

  performOcrWithScreenshot: (buffer: Buffer): Promise<OcrResponse> =>
    ipcRenderer.invoke('perform-ocr-with-screenshot', buffer),
  getOcrStatus: () => ipcRenderer.invoke('get-ocr-status'),
  onOcrStatusChanged: (listener: (status: OcrStatus) => void) => {
    const handler = (_event: IpcRendererEvent, status: OcrStatus) => {
      listener(status);
    };

    ipcRenderer.on('ocr-status-changed', handler);

    return () => {
      ipcRenderer.removeListener('ocr-status-changed', handler);
    };
  },

  getDictionaryEntryOfWord: (word: string): Promise<DictionaryEntry | null> =>
    ipcRenderer.invoke('get-dictionary-entry-of-word', word),
  createDictionaryEntry: (
    dictionaryId: string,
    entry: CreateDictionaryEntryPayload
  ): Promise<void> =>
    ipcRenderer.invoke('create-dictionary-entry', dictionaryId, entry),
  deleteDictionaryEntry: (
    dictionaryId: string,
    entryId: string
  ): Promise<void> =>
    ipcRenderer.invoke('delete-dictionary-entry', dictionaryId, entryId),
  updateDictionaryEntry: (
    dictionaryId: string,
    entryId: string,
    payload: UpdateDictionaryEntryPayload
  ): Promise<void> =>
    ipcRenderer.invoke(
      'update-dictionary-entry',
      dictionaryId,
      entryId,
      payload
    ),

  getDictionaries: () => ipcRenderer.invoke('get-dictionaries'),
  searchDictionaries: (queryString: string, options: DictionarySearchOptions) =>
    ipcRenderer.invoke('search-dictionaries', queryString, options),
  createDictionary: (dictionary: CreateDictionaryPayload) =>
    ipcRenderer.invoke('create-dictionary', dictionary),
  deleteDictionary: (id: string) => ipcRenderer.invoke('delete-dictionary', id),
  updateDictionary: (dictionary: UpdateDictionaryPayload) =>
    ipcRenderer.invoke('update-dictionary', dictionary),

  getPreferences: () => ipcRenderer.invoke('get-preferences'),
  setPreference: (
    key: keyof UserPreferences,
    value: UserPreferences[keyof UserPreferences]
  ) => ipcRenderer.invoke('set-preference', key, value),

  getSystemOs: () => ipcRenderer.invoke('get-system-os'),

  openExternalLink: (url: string) =>
    ipcRenderer.invoke('open-external-link', url),
  getAppVersion: () => ipcRenderer.invoke('get-app-version'),
});
