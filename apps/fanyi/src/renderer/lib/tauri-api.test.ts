import { Buffer } from 'buffer';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createTauriApi, installTauriApi, isTauriRuntime } from './tauri-api';

import { OcrResponse } from '@shared/types/ocr';
import {
  AddScreenshotPresetPayload,
  CustomScreenshotPreset,
  TriggerScreenshotWithPresetPayload,
} from '@shared/types/screenshot';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(),
}));

const electronApi = {} as Window['api'];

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

beforeEach(() => {
  vi.clearAllMocks();
});

afterEach(() => {
  delete (window as Window & { __TAURI_INTERNALS__?: unknown })
    .__TAURI_INTERNALS__;
});

describe('Tauri API facade', () => {
  it('does not take over window.api outside Tauri', () => {
    window.api = electronApi;

    expect(isTauriRuntime()).toBe(false);
    installTauriApi();

    expect(window.api).toBe(electronApi);
  });

  it('installs the facade when the Tauri internals are present', () => {
    (window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ =
      {};
    window.api = electronApi;

    expect(isTauriRuntime()).toBe(true);
    installTauriApi();

    expect(window.api).not.toBe(electronApi);
  });

  it('rejects methods that are not ported yet', async () => {
    const api = createTauriApi();

    await expect(api.getDictionaryEntryOfWord('你好')).rejects.toThrow(
      'not ported to Tauri yet'
    );
  });

  it('opens external links through the Tauri command', async () => {
    const url = 'https://example.com/docs';
    const api = createTauriApi();

    await api.openExternalLink(url);

    expect(invoke).toHaveBeenCalledWith('open_external_link', { url });
  });

  it('returns empty arrays where the existing type requires one', async () => {
    const api = createTauriApi();

    await expect(api.getDictionaries()).resolves.toEqual([]);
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
    expect(invoke).toHaveBeenCalledWith('take_screenshot_with_preset', {
      preset,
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

  it('When adding a screenshot preset, then it invokes add_screenshot_preset', async () => {
    const api = createTauriApi();
    const preset = buildPresetPayload();

    await api.addScreenshotPreset(preset);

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
