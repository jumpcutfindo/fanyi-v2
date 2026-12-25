import { invoke } from '@tauri-apps/api/core';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createTauriApi, installTauriApi, isTauriRuntime } from './tauri-api';

import {
  AddScreenshotPresetPayload,
  CustomScreenshotPreset,
} from '@shared/types/screenshot';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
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

    await expect(api.enableKeybinds()).rejects.toThrow(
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

    await expect(api.getUsedKeybinds()).resolves.toEqual([]);
    await expect(api.getDictionaries()).resolves.toEqual([]);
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
});
