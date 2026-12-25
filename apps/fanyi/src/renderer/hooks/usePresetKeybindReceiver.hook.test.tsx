import { Buffer } from 'buffer';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { usePresetKeybindReceiver } from './usePresetKeybindReceiver.hook';

import {
  CustomScreenshotPreset,
  TriggerScreenshotWithPresetPayload,
} from '@shared/types/screenshot';
import { useTabStore } from '@renderer/stores/useTabStore';

function createWrapper(queryClient: QueryClient) {
  return function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
    );
  };
}

const png = new Uint8Array([137, 80, 78, 71]);

let preset: CustomScreenshotPreset;
let queryClient: QueryClient;
let takeTriggeredScreenshot: ReturnType<typeof vi.fn>;
let emitTrigger:
  | ((payload: TriggerScreenshotWithPresetPayload) => unknown)
  | undefined;

afterAll(() => {
  delete (URL as unknown as Record<string, unknown>).createObjectURL;
  delete (URL as unknown as Record<string, unknown>).revokeObjectURL;
});

beforeEach(() => {
  vi.clearAllMocks();
  useTabStore.setState({ tabs: [], activeTab: null, previewTab: null });
  URL.createObjectURL = vi.fn(() => 'blob:mock-trigger');
  URL.revokeObjectURL = vi.fn();

  preset = {
    id: 'preset-1',
    type: 'custom',
    name: 'Mail monitor',
    description: 'Capture the mail window',
    options: {
      type: 'screen',
      sourceId: 'screen:0',
      crop: { x: 0, y: 0, width: 800, height: 600 },
    },
    keybind: 'Ctrl + Shift + M',
  };
  takeTriggeredScreenshot = vi.fn().mockResolvedValue(png.buffer);
  window.api = {
    getScreenshotPresets: vi.fn().mockResolvedValue([preset]),
    getOcrStatus: vi.fn().mockResolvedValue('available'),
    onOcrStatusChanged: vi.fn(() => () => {}),
    onTriggerScreenshotWithPreset: vi.fn(
      (listener: (payload: TriggerScreenshotWithPresetPayload) => void) => {
        emitTrigger = listener;
        return () => {};
      }
    ),
    takeTriggeredScreenshot,
  } as unknown as Window['api'];

  queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  queryClient.setQueryData(['screenshot-presets'], [preset]);
  queryClient.setQueryData(['ocr-status'], 'available');
});

describe('usePresetKeybindReceiver', () => {
  it('When a preset trigger arrives, then it loads token bytes and opens a translation tab', async () => {
    renderHook(() => usePresetKeybindReceiver(), {
      wrapper: createWrapper(queryClient),
    });

    await act(async () => {
      await emitTrigger?.({ presetId: preset.id, token: 'trigger-token' });
    });

    expect(takeTriggeredScreenshot).toHaveBeenCalledWith('trigger-token');
    expect(useTabStore.getState().tabs).toEqual([
      expect.objectContaining({
        type: 'translation',
        title: preset.name,
        preset,
        screenshotBuffer: Buffer.from(png),
      }),
    ]);
  });
});
