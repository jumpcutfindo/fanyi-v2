import { Buffer } from 'buffer';
import {
  afterAll,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import { useTabStore } from './useTabStore';

import { ScreenshotPreset } from '@shared/types/screenshot';
import { ocrWithScreenshotQueryKey } from '@renderer/features/translation/queries/getOcrWithScreenshot.query';
import { queryClient } from '@renderer/query';

const createObjectURL = vi.fn<(blob: Blob) => string>();
const revokeObjectURL = vi.fn<(url: string) => void>();

let urlCounter = 0;

// jsdom does not implement object URLs, so stub them for these tests.
beforeAll(() => {
  URL.createObjectURL = createObjectURL;
  URL.revokeObjectURL = revokeObjectURL;
});

afterAll(() => {
  delete (URL as unknown as Record<string, unknown>).createObjectURL;
  delete (URL as unknown as Record<string, unknown>).revokeObjectURL;
});

beforeEach(() => {
  urlCounter = 0;
  createObjectURL.mockReset();
  createObjectURL.mockImplementation(() => `blob:mock-${++urlCounter}`);
  revokeObjectURL.mockReset();
  queryClient.clear();
  useTabStore.setState({ tabs: [], activeTab: null, previewTab: null });
});

const preset: ScreenshotPreset = {
  id: 'preset-1',
  type: 'temporary',
  name: 'Preset',
  description: '',
};

function addTranslationTab(options?: { setActive?: boolean; bytes?: string }) {
  const buffer = Buffer.from(options?.bytes ?? 'screenshot');

  useTabStore.getState().addTab(
    {
      type: 'translation',
      title: 'Translation',
      preset,
      screenshotBuffer: buffer,
    },
    options
  );

  return buffer;
}

describe('useTabStore', () => {
  it('stores an object URL and the OCR bytes instead of a data URI', () => {
    const buffer = addTranslationTab({ setActive: true });

    const [tab] = useTabStore.getState().tabs;

    expect(tab.type).toBe('translation');
    expect(useTabStore.getState().activeTab?.id).toBe(tab.id);

    if (tab.type !== 'translation') {
      throw new Error('expected a translation tab');
    }

    expect(tab.screenshotUrl).toBe('blob:mock-1');
    // The bytes are kept by reference so re-renders do not re-decode anything.
    expect(tab.screenshotBuffer).toBe(buffer);
    expect(tab).not.toHaveProperty('screenshot');

    expect(createObjectURL).toHaveBeenCalledTimes(1);
    const blob = createObjectURL.mock.calls[0][0];
    expect(blob).toBeInstanceOf(Blob);
    expect(blob.type).toBe('image/png');
    expect(blob.size).toBe(buffer.length);
  });

  it('revokes the URL and drops the OCR cache when a tab is removed', () => {
    addTranslationTab({ setActive: true });
    const [tab] = useTabStore.getState().tabs;

    if (tab.type !== 'translation') {
      throw new Error('expected a translation tab');
    }

    queryClient.setQueryData(ocrWithScreenshotQueryKey(tab.id), {
      cached: true,
    });

    useTabStore.getState().removeTab(tab.id);

    expect(useTabStore.getState().tabs).toHaveLength(0);
    expect(useTabStore.getState().activeTab).toBeFalsy();
    expect(revokeObjectURL).toHaveBeenCalledTimes(1);
    expect(revokeObjectURL).toHaveBeenCalledWith(tab.screenshotUrl);
    expect(
      queryClient.getQueryData(ocrWithScreenshotQueryKey(tab.id))
    ).toBeUndefined();
  });

  it('keeps the existing active-tab switching behavior on removal', () => {
    addTranslationTab({ bytes: 'a' });
    addTranslationTab({ bytes: 'b' });
    addTranslationTab({ bytes: 'c' });

    const [first, second, third] = useTabStore.getState().tabs;

    useTabStore.getState().setActiveTab(second.id);
    expect(useTabStore.getState().activeTab?.id).toBe(second.id);

    useTabStore.getState().removeTab(second.id);

    expect(useTabStore.getState().tabs.map((tab) => tab.id)).toEqual([
      first.id,
      third.id,
    ]);
    expect(useTabStore.getState().activeTab?.id).toBe(third.id);

    useTabStore.getState().removeTab(third.id);
    expect(useTabStore.getState().activeTab?.id).toBe(first.id);
  });

  it('revokes the previous URL when a tab is replaced', () => {
    addTranslationTab({ setActive: true });
    const [tab] = useTabStore.getState().tabs;

    if (tab.type !== 'translation') {
      throw new Error('expected a translation tab');
    }

    useTabStore.getState().updateTab({
      ...tab,
      screenshotUrl: 'blob:replacement',
    });

    expect(revokeObjectURL).toHaveBeenCalledTimes(1);
    expect(revokeObjectURL).toHaveBeenCalledWith(tab.screenshotUrl);
    expect(useTabStore.getState().activeTab).toMatchObject({
      screenshotUrl: 'blob:replacement',
    });
  });

  it('never creates or revokes object URLs for preview tabs', () => {
    useTabStore
      .getState()
      .setPreviewTab(
        { type: 'preview', title: 'Preview', activePreset: null },
        { setActive: true }
      );

    const previewTab = useTabStore.getState().previewTab;

    expect(previewTab).not.toBeNull();
    expect(useTabStore.getState().activeTab?.id).toBe(previewTab?.id);
    expect(createObjectURL).not.toHaveBeenCalled();

    useTabStore.getState().removeTab(previewTab!.id);

    expect(useTabStore.getState().previewTab).toBeNull();
    expect(revokeObjectURL).not.toHaveBeenCalled();
  });

  it('updates the preview preset without replacing the active preview tab', () => {
    const initialPreset = {
      id: 'preset-1',
      name: 'Preset',
      description: '',
      type: 'custom' as const,
      options: { type: 'screen' as const, sourceId: 'screen:0:0' },
    };
    const updatedPreset = {
      ...initialPreset,
      options: {
        type: 'screen' as const,
        sourceId: 'screen:name:\\\\.\\DISPLAY1',
      },
    };

    useTabStore
      .getState()
      .setPreviewTab(
        { type: 'preview', title: 'Preview', activePreset: initialPreset },
        { setActive: true }
      );
    const previewTabId = useTabStore.getState().previewTab!.id;

    useTabStore.getState().updatePreviewPreset(updatedPreset);

    expect(useTabStore.getState().previewTab).toMatchObject({
      id: previewTabId,
      activePreset: updatedPreset,
    });
    expect(useTabStore.getState().activeTab).toMatchObject({
      id: previewTabId,
      activePreset: updatedPreset,
    });
  });
});
