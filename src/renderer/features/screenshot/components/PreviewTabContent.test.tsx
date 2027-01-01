import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  CustomScreenshotPreset,
  ScreenshotErrorCode,
  ScreenshotSource,
} from '@shared/types/screenshot';
import { PreviewTabContent } from '@renderer/features/screenshot/components/PreviewTabContent';
import { useTabStore } from '@renderer/stores/useTabStore';

const screenSources: ScreenshotSource[] = [
  {
    type: 'screen',
    id: 'screen:name:\\\\.\\DISPLAY1',
    name: 'Primary Display',
    size: { width: 2560, height: 1440 },
  },
  {
    type: 'screen',
    id: 'screen:name:\\\\.\\DISPLAY2',
    name: 'Secondary Display',
    size: { width: 1920, height: 1080 },
  },
];

function makePreset(sourceId: string): CustomScreenshotPreset {
  return {
    id: 'preset-1',
    name: 'Screen preset',
    description: '',
    type: 'custom',
    options: { type: 'screen', sourceId },
  };
}

function renderPreview(preset: CustomScreenshotPreset) {
  const previewTab = {
    id: 'preview-1',
    type: 'preview' as const,
    title: 'Preview',
    createdOn: new Date(),
    activePreset: preset,
  };
  useTabStore.setState({
    tabs: [],
    activeTab: previewTab,
    previewTab,
  });

  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });

  return render(
    <QueryClientProvider client={queryClient}>
      <PreviewTabContent tab={previewTab} />
    </QueryClientProvider>
  );
}

describe('PreviewTabContent source recovery', () => {
  let getScreenshotWithPreset: ReturnType<typeof vi.fn>;
  let getScreenshotSources: ReturnType<typeof vi.fn>;
  let updateScreenshotPreset: ReturnType<typeof vi.fn>;

  beforeAll(() => {
    Element.prototype.hasPointerCapture = () => false;
    Element.prototype.setPointerCapture = () => {};
    Element.prototype.releasePointerCapture = () => {};
    Element.prototype.scrollIntoView = () => {};
  });

  beforeEach(() => {
    useTabStore.setState({ tabs: [], activeTab: null, previewTab: null });
    getScreenshotWithPreset = vi.fn().mockRejectedValue({
      code: ScreenshotErrorCode.ScreenUnavailable,
      message: 'No screen found to capture.',
    });
    getScreenshotSources = vi.fn().mockResolvedValue(screenSources);
    updateScreenshotPreset = vi.fn().mockResolvedValue(undefined);

    window.api = {
      getScreenshotWithPreset,
      getScreenshotSources,
      getOcrStatus: vi.fn().mockResolvedValue('available'),
      onOcrStatusChanged: vi.fn().mockReturnValue(() => {}),
      updateScreenshotPreset,
    } as unknown as Window['api'];
  });

  it('explains the missing source and applies the suggested screen', async () => {
    renderPreview(makePreset('screen:1:0'));

    expect(
      await screen.findByText(
        /The screen saved in this preset is no longer available/
      )
    ).toBeInTheDocument();
    expect(
      await screen.findByLabelText('Suggested screen')
    ).toBeInTheDocument();

    fireEvent.click(
      screen.getByRole('button', { name: 'Use selected screen' })
    );

    await waitFor(() =>
      expect(updateScreenshotPreset).toHaveBeenCalledTimes(1)
    );
    expect(updateScreenshotPreset).toHaveBeenCalledWith({
      ...makePreset('screen:1:0'),
      options: {
        type: 'screen',
        sourceId: 'screen:name:\\\\.\\DISPLAY2',
      },
    });
    await waitFor(() =>
      expect(
        useTabStore.getState().previewTab?.activePreset?.options.sourceId
      ).toBe('screen:name:\\\\.\\DISPLAY2')
    );
  });

  it('lets the user choose a different available screen before applying it', async () => {
    renderPreview(makePreset('screen:1:0'));

    const trigger = await screen.findByLabelText('Suggested screen');
    trigger.focus();
    fireEvent.keyDown(trigger, { key: 'ArrowDown' });
    fireEvent.click(
      await screen.findByRole('option', { name: /Primary Display/ })
    );

    fireEvent.click(
      screen.getByRole('button', { name: 'Use selected screen' })
    );

    await waitFor(() =>
      expect(updateScreenshotPreset).toHaveBeenCalledTimes(1)
    );
    expect(updateScreenshotPreset).toHaveBeenCalledWith(
      expect.objectContaining({
        options: {
          type: 'screen',
          sourceId: 'screen:name:\\\\.\\DISPLAY1',
        },
      })
    );
  });

  it('keeps the generic error UI for failures unrelated to a missing source', async () => {
    getScreenshotWithPreset.mockRejectedValue({
      code: ScreenshotErrorCode.InvalidCrop,
      message:
        'crop rectangle (0, 0, 10x10) does not intersect the 0x0 captured image',
    });

    renderPreview(makePreset('screen:0:0'));

    expect(
      await screen.findByText(
        /crop rectangle \(0, 0, 10x10\) does not intersect/
      )
    ).toBeInTheDocument();
    expect(screen.queryByLabelText('Suggested screen')).not.toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Retry capture' })
    ).toBeInTheDocument();
  });
});
