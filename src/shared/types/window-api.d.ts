import type { Buffer } from 'buffer';

import type {
  CreateDictionaryEntryPayload,
  CreateDictionaryEntryResult,
  CreateDictionaryPayload,
  DictionaryEntry,
  DictionaryMinimal,
  DictionarySearchOptions,
  UpdateDictionaryEntryPayload,
  UpdateDictionaryEntryResult,
  UpdateDictionaryPayload,
} from '@shared/types/dictionary';
import type { OcrResponse, OcrStatus } from '@shared/types/ocr';
import type { UserPreferences } from '@shared/types/preferences';
import type {
  AddScreenshotPresetPayload,
  CustomScreenshotPreset,
  ScreenshotSource,
  TriggerScreenshotWithPresetPayload,
} from '@shared/types/screenshot';
import type { WordDetails, WordDetailsQuery } from '@shared/types/word-details';

declare global {
  interface Window {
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

      /** Rejects with a serialized `ScreenshotError` on capture failure. */
      getScreenshotWithPreset: (
        preset: CustomScreenshotPreset
      ) => Promise<Buffer | Uint8Array | ArrayBuffer>;
      getScreenshotSources: () => Promise<ScreenshotSource[]>;

      getDictionaryEntryOfWord(word: string): Promise<DictionaryEntry | null>;
      getWordDetails(query: WordDetailsQuery): Promise<WordDetails | null>;
      createDictionaryEntry(
        dictionaryId: string,
        entry: CreateDictionaryEntryPayload
      ): Promise<CreateDictionaryEntryResult>;
      deleteDictionaryEntry(
        dictionaryId: string,
        entryId: string
      ): Promise<void>;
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
}

export {};
