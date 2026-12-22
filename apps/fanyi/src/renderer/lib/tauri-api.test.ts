import { invoke } from '@tauri-apps/api/core';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createTauriApi, installTauriApi, isTauriRuntime } from './tauri-api';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

const electronApi = {} as Window['api'];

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

    await expect(api.getScreenshotSources()).resolves.toEqual([]);
    await expect(api.getUsedKeybinds()).resolves.toEqual([]);
    await expect(api.getDictionaries()).resolves.toEqual([]);
  });
});
