/// <reference types="vite-plugin-electron/electron-env" />

declare namespace NodeJS {
  interface ProcessEnv {
    /**
     * The built directory structure
     *
     * ```tree
     * ├─┬─┬ dist
     * │ │ └── index.html
     * │ │
     * │ ├─┬ dist-electron
     * │ │ ├── main.js
     * │ │ └── preload.js
     * │
     * ```
     */
    APP_ROOT: string;
    /** /dist/ or /public/ */
    VITE_PUBLIC: string;
  }
}

// Used in Renderer process, expose in `preload.ts`
interface Window {
  ipcRenderer: import('electron').IpcRenderer;
  api: {
    getOcrStatus: () => Promise<OcrStatus>;
    onOcrStatusChanged: (listener: (status: OcrStatus) => void) => () => void;
    performOcrWithScreenshot: (buffer: Buffer) => Promise<OcrResponse>;

    addScreenshotPreset: (
      preset: AddScreenshotPresetPayload
    ) => Promise<CustomScreenshotPreset>;
    getScreenshotPresets: () => Promise<CustomScreenshotPreset[]>;
    updateScreenshotPreset: (preset: CustomScreenshotPreset) => Promise<void>;
    deleteScreenshotPreset: (id: string) => Promise<void>;

    enableKeybinds: () => Promise<void>;
    disableKeybinds: () => Promise<void>;
    getUsedKeybinds: () => Promise<string[]>;
    onTriggerScreenshotWithPreset: (
      listener: (payload: TriggerScreenshotWithPresetPayload) => void
    ) => () => void;
    takeTriggeredScreenshot: (
      token: string
    ) => Promise<Buffer | Uint8Array | ArrayBuffer>;

    getScreenshotWithPreset: (
      preset: CustomScreenshotPreset
    ) => Promise<Buffer | Uint8Array | ArrayBuffer>;
    getScreenshotSources: () => Promise<ScreenshotSource[]>;

    getDictionaryEntryOfWord(word: string): Promise<DictionaryEntry | null>;
    createDictionaryEntry(
      dictionaryId: string,
      entry: CreateDictionaryEntryPayload
    ): Promise<CreateDictionaryEntryResult>;
    deleteDictionaryEntry(dictionaryId: string, entryId: string): Promise<void>;
    updateDictionaryEntry(
      dictionaryId: string,
      entryId: string,
      payload: UpdateDictionaryEntryPayload
    ): Promise<UpdateDictionaryEntryResult>;

    getDictionaries(): Promise<DictionaryMinimal[]>;
    searchDictionaries(
      queryString: string,
      options: DictionarySearchOptions
    ): Promise<DictionaryEntry[]>;
    createDictionary(
      dictionary: CreateDictionaryPayload
    ): Promise<DictionaryMinimal>;
    deleteDictionary(id: string): Promise<void>;
    updateDictionary(
      dictionary: UpdateDictionaryPayload
    ): Promise<DictionaryMinimal>;

    getPreferences: () => Promise<UserPreferences>;
    setPreference: (
      key: keyof UserPreferences,
      value: UserPreferences[keyof UserPreferences]
    ) => Promise<void>;

    getSystemOs: () => Promise<string>;
    openExternalLink: (url: string) => Promise<void>;
    getAppVersion: () => Promise<string>;
  };
}
