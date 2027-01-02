import { Buffer } from 'buffer';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { buildWordDetails } from '../../test/data/wordDetails';
import { createTauriApi, installTauriApi } from './tauri-api';

import {
  CreateDictionaryEntryPayload,
  CreateDictionaryPayload,
  DictionaryEntry,
  DictionaryMinimal,
  DictionarySearchOptions,
  UpdateDictionaryPayload,
} from '@shared/types/dictionary';
import { OcrResponse } from '@shared/types/ocr';
import {
  AddScreenshotPresetPayload,
  CustomScreenshotPreset,
  TriggerScreenshotWithPresetPayload,
} from '@shared/types/screenshot';
import { WordDetailsQuery } from '@shared/types/word-details';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(),
}));

const buildPresetPayload = (
  overrides: Partial<AddScreenshotPresetPayload> = {}
): AddScreenshotPresetPayload => ({
  name: 'Email monitor',
  description: 'Capture the mail window',
  type: 'custom',
  options: {
    type: 'screen',
    sourceId: 'screen:0:0',
    crop: { x: 100, y: 80, width: 800, height: 600 },
  },
  ...overrides,
});

const buildPreset = (
  overrides: Partial<CustomScreenshotPreset> = {}
): CustomScreenshotPreset => ({
  id: '5d7c1c3e-6a4f-4e1b-9c1d-2f5c8a7b9e01',
  ...buildPresetPayload(),
  ...overrides,
});

const buildDictionary = (
  overrides: Partial<DictionaryMinimal> = {}
): DictionaryMinimal => ({
  id: 'local-favorites',
  type: 'custom',
  name: 'My Words',
  createdOn: new Date('2026-01-01T00:00:00.000Z'),
  modifiedOn: new Date('2026-01-02T00:00:00.000Z'),
  wordCount: 2,
  ...overrides,
});

const buildDictionaryEntryPayload = (
  overrides: Partial<CreateDictionaryEntryPayload> = {}
): CreateDictionaryEntryPayload => ({
  simplified: '你好世界',
  traditional: '你好世界',
  pinyin: 'ni3 hao3 shi4 jie4',
  definitions: ['hello world', 'greeting'],
  ...overrides,
});

beforeEach(() => {
  vi.clearAllMocks();
});

describe('Tauri API facade', () => {
  it('installs the Tauri facade on window.api', () => {
    const previousApi = {} as Window['api'];
    window.api = previousApi;

    installTauriApi();

    expect(window.api).not.toBe(previousApi);
    expect(window.api.getAppVersion).toEqual(expect.any(Function));
  });

  it('When looking up a dictionary word, then it invokes get_dictionary_entry_of_word', async () => {
    const api = createTauriApi();
    const entry: DictionaryEntry = {
      id: 'entry-id',
      traditional: '你好',
      simplified: '你好',
      pinyin: 'nǐ hǎo',
      definitions: [
        {
          definition: 'hello',
          sourceDictionaryName: 'Default (CEDICT)',
          dictionaryType: 'system',
          links: [],
        },
      ],
    };
    vi.mocked(invoke).mockResolvedValueOnce(entry);

    await expect(api.getDictionaryEntryOfWord('你好')).resolves.toBe(entry);
    expect(invoke).toHaveBeenCalledWith('get_dictionary_entry_of_word', {
      word: '你好',
    });
  });

  it('When looking up word details, then it invokes get_word_details with the query', async () => {
    const api = createTauriApi();
    const query: WordDetailsQuery = { simplified: '委屈', traditional: '委屈' };
    const details = buildWordDetails({
      simplified: query.simplified,
      traditional: query.traditional,
    });
    vi.mocked(invoke).mockResolvedValueOnce(details);

    await expect(api.getWordDetails(query)).resolves.toEqual(details);
    expect(invoke).toHaveBeenCalledWith('get_word_details', { query });
  });

  it('When searching dictionaries, then it invokes search_dictionaries with the query and options', async () => {
    const api = createTauriApi();
    const options: DictionarySearchOptions = {
      space: 'all',
      offset: 0,
      limit: 20,
    };
    const entries: DictionaryEntry[] = [
      {
        id: 'entry-id',
        traditional: '電腦',
        simplified: '电脑',
        pinyin: 'diàn nǎo',
        definitions: [
          {
            definition: 'computer',
            sourceDictionaryName: 'Default (CEDICT)',
            dictionaryType: 'system',
            links: [],
          },
        ],
      },
    ];
    vi.mocked(invoke).mockResolvedValueOnce(entries);

    await expect(api.searchDictionaries('电脑', options)).resolves.toEqual(
      entries
    );
    expect(invoke).toHaveBeenCalledWith('search_dictionaries', {
      queryString: '电脑',
      options,
    });
  });

  it('When reading dictionaries, then it invokes get_dictionaries and revives dates', async () => {
    const api = createTauriApi();
    const createdOn = '2026-01-01T00:00:00.000Z';
    const modifiedOn = '2026-01-02T00:00:00.000Z';
    vi.mocked(invoke).mockResolvedValueOnce([
      {
        id: 'default',
        type: 'system',
        name: 'Default (CEDICT)',
        createdOn,
        modifiedOn,
        wordCount: 117392,
      },
    ]);
    const expected: DictionaryMinimal[] = [
      {
        id: 'default',
        type: 'system',
        name: 'Default (CEDICT)',
        createdOn: new Date(createdOn),
        modifiedOn: new Date(modifiedOn),
        wordCount: 117392,
      },
    ];

    await expect(api.getDictionaries()).resolves.toEqual(expected);
    expect(invoke).toHaveBeenCalledWith('get_dictionaries');
  });

  it('When creating a dictionary, then it invokes create_dictionary and revives dates', async () => {
    const api = createTauriApi();
    const payload: CreateDictionaryPayload = {
      name: 'Travel Words',
      url: 'https://example.com/travel',
    };
    const expected = buildDictionary({
      name: payload.name,
      wordCount: 0,
    });
    vi.mocked(invoke).mockResolvedValueOnce({
      ...expected,
      createdOn: expected.createdOn.toISOString(),
      modifiedOn: expected.modifiedOn.toISOString(),
    });

    const result = await api.createDictionary(payload);

    expect(invoke).toHaveBeenCalledWith('create_dictionary', {
      dictionary: payload,
    });
    expect(result).toEqual(expected);
  });

  it('When updating a dictionary, then it invokes update_dictionary and revives dates', async () => {
    const api = createTauriApi();
    const payload: UpdateDictionaryPayload = {
      id: 'local-favorites',
      name: 'Updated Words',
      url: 'https://example.com/updated',
    };
    const expected = buildDictionary({ name: payload.name });
    vi.mocked(invoke).mockResolvedValueOnce({
      ...expected,
      createdOn: expected.createdOn.toISOString(),
      modifiedOn: expected.modifiedOn.toISOString(),
    });

    const result = await api.updateDictionary(payload);

    expect(invoke).toHaveBeenCalledWith('update_dictionary', {
      dictionary: payload,
    });
    expect(result).toEqual(expected);
  });

  it('When deleting a dictionary, then it invokes delete_dictionary with the id', async () => {
    const api = createTauriApi();
    const id = buildDictionary().id;

    await api.deleteDictionary(id);

    expect(invoke).toHaveBeenCalledWith('delete_dictionary', { id });
  });

  it('When creating a dictionary entry, then it invokes create_dictionary_entry with camelCase args', async () => {
    const api = createTauriApi();
    const dictionaryId = buildDictionary().id;
    const entry = buildDictionaryEntryPayload();
    const result = { status: 'success' as const };
    vi.mocked(invoke).mockResolvedValueOnce(result);

    await expect(
      api.createDictionaryEntry(dictionaryId, entry)
    ).resolves.toEqual(result);
    expect(invoke).toHaveBeenCalledWith('create_dictionary_entry', {
      dictionaryId,
      entry,
    });
  });

  it('When updating a dictionary entry, then it invokes update_dictionary_entry with camelCase args', async () => {
    const api = createTauriApi();
    const dictionaryId = buildDictionary().id;
    const entryId = 'entry-1';
    const payload = buildDictionaryEntryPayload({ simplified: '世界你好' });
    const result = { status: 'duplicate' as const };
    vi.mocked(invoke).mockResolvedValueOnce(result);

    await expect(
      api.updateDictionaryEntry(dictionaryId, entryId, payload)
    ).resolves.toEqual(result);
    expect(invoke).toHaveBeenCalledWith('update_dictionary_entry', {
      dictionaryId,
      entryId,
      payload,
    });
  });

  it('When deleting a dictionary entry, then it invokes delete_dictionary_entry with camelCase args', async () => {
    const api = createTauriApi();
    const dictionaryId = buildDictionary().id;
    const entryId = 'entry-1';

    await api.deleteDictionaryEntry(dictionaryId, entryId);

    expect(invoke).toHaveBeenCalledWith('delete_dictionary_entry', {
      dictionaryId,
      entryId,
    });
  });

  it('opens external links through the Tauri command', async () => {
    const url = 'https://example.com/docs';
    const api = createTauriApi();

    await api.openExternalLink(url);

    expect(invoke).toHaveBeenCalledWith('open_external_link', { url });
  });

  it('When reading used keybinds, then it invokes get_used_keybinds', async () => {
    const api = createTauriApi();
    const used = ['Ctrl + Shift + A'];
    vi.mocked(invoke).mockResolvedValueOnce(used);

    await expect(api.getUsedKeybinds()).resolves.toEqual(used);
    expect(invoke).toHaveBeenCalledWith('get_used_keybinds');
  });

  it('When enabling and disabling keybinds, then it invokes the keybind commands', async () => {
    const api = createTauriApi();

    await api.enableKeybinds();
    await api.disableKeybinds();

    expect(invoke).toHaveBeenNthCalledWith(1, 'enable_keybinds');
    expect(invoke).toHaveBeenNthCalledWith(2, 'disable_keybinds');
  });

  it('When taking a triggered screenshot, then it invokes take_triggered_screenshot', async () => {
    const api = createTauriApi();
    const token = 'trigger-token';
    const png = new Uint8Array([137, 80, 78, 71]).buffer;
    vi.mocked(invoke).mockResolvedValueOnce(png);

    await expect(api.takeTriggeredScreenshot(token)).resolves.toBe(png);
    expect(invoke).toHaveBeenCalledWith('take_triggered_screenshot', { token });
  });

  it('When a preset trigger event arrives, then the listener receives its payload', async () => {
    let emit: (payload: TriggerScreenshotWithPresetPayload) => void = () => {};
    vi.mocked(listen).mockImplementationOnce(async (_name, callback) => {
      emit = (payload) => callback({ payload } as never);
      return () => {};
    });
    const listener = vi.fn();
    createTauriApi().onTriggerScreenshotWithPreset(listener);
    await Promise.resolve();

    const payload = { presetId: 'preset-1', token: 'trigger-token' };
    emit(payload);

    expect(listen).toHaveBeenCalledWith(
      'trigger-screenshot-with-preset',
      expect.any(Function)
    );
    expect(listener).toHaveBeenCalledWith(payload);
  });

  it('When enumerating screenshot sources, then it invokes get_screenshot_sources', async () => {
    const api = createTauriApi();
    const sources = [
      {
        type: 'screen' as const,
        id: 'screen:0:0',
        name: 'Screen 1',
        size: { width: 2560, height: 1440 },
      },
    ];
    vi.mocked(invoke).mockResolvedValueOnce(sources);

    await expect(api.getScreenshotSources()).resolves.toEqual(sources);
    expect(invoke).toHaveBeenCalledWith('get_screenshot_sources');
  });

  it('When capturing a screenshot with a preset, then it returns the raw command bytes', async () => {
    const api = createTauriApi();
    const preset = buildPreset();
    const bytes = new Uint8Array([137, 80, 78, 71]).buffer;
    vi.mocked(invoke).mockResolvedValueOnce(bytes);

    await expect(api.getScreenshotWithPreset(preset)).resolves.toBe(bytes);
    expect(invoke).toHaveBeenCalledWith('take_screenshot_with_options', {
      options: preset.options,
    });
  });

  it('When reading and writing preferences, then it invokes the preference commands', async () => {
    const api = createTauriApi();

    await api.getPreferences();
    await api.setPreference('isDarkMode', true);

    expect(invoke).toHaveBeenNthCalledWith(1, 'get_preferences');
    expect(invoke).toHaveBeenNthCalledWith(2, 'set_preference', {
      key: 'isDarkMode',
      value: true,
    });
  });

  it('When adding a screenshot preset, then it returns the created preset from add_screenshot_preset', async () => {
    const api = createTauriApi();
    const preset = buildPresetPayload();
    const created = { ...preset, id: 'created-preset-id' };
    vi.mocked(invoke).mockResolvedValueOnce(created);

    await expect(api.addScreenshotPreset(preset)).resolves.toEqual(created);
    expect(invoke).toHaveBeenCalledWith('add_screenshot_preset', { preset });
  });

  it('When updating a screenshot preset, then it invokes update_screenshot_preset', async () => {
    const api = createTauriApi();
    const preset = buildPreset();

    await api.updateScreenshotPreset(preset);

    expect(invoke).toHaveBeenCalledWith('update_screenshot_preset', { preset });
  });

  it('When deleting a screenshot preset, then it invokes delete_screenshot_preset', async () => {
    const api = createTauriApi();
    const id = buildPreset().id;

    await api.deleteScreenshotPreset(id);

    expect(invoke).toHaveBeenCalledWith('delete_screenshot_preset', { id });
  });

  it('When reading screenshot presets, then it invokes get_screenshot_presets', async () => {
    const api = createTauriApi();

    await api.getScreenshotPresets();

    expect(invoke).toHaveBeenCalledWith('get_screenshot_presets');
  });

  it('When performing OCR on a screenshot, then it sends raw PNG bytes without base64', async () => {
    const api = createTauriApi();
    const screenshot = Buffer.from([137, 80, 78, 71]);
    const response: OcrResponse = {
      ocrResult: {
        results: [
          {
            coordinates: [
              [0, 0],
              [100, 0],
              [100, 20],
              [0, 20],
            ],
            text: '你好世界',
            confidence: 0.98,
          },
        ],
        segmented_text: [],
      },
      translations: [],
    };
    vi.mocked(invoke).mockResolvedValueOnce(response);

    await expect(api.performOcrWithScreenshot(screenshot)).resolves.toBe(
      response
    );
    expect(invoke).toHaveBeenCalledWith(
      'perform_ocr_with_screenshot',
      new Uint8Array([137, 80, 78, 71])
    );
  });
});
