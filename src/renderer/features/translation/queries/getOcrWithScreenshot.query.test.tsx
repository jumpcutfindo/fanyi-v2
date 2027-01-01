import { Buffer } from 'buffer';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderHook, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { useGetOcrWithScreenshotQuery } from './getOcrWithScreenshot.query';

import { OcrResponse } from '@shared/types/ocr';

function createWrapper(queryClient: QueryClient) {
  return function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
    );
  };
}

const response: OcrResponse = {
  ocrResult: { results: [], segmented_text: [] },
  translations: [],
};

describe('useGetOcrWithScreenshotQuery', () => {
  it('runs OCR once per tab and reuses the cached result across remounts', async () => {
    const perform = vi.fn().mockResolvedValue(response);
    window.api = {
      performOcrWithScreenshot: perform,
    } as unknown as Window['api'];

    // Default QueryClient (retry: 3) to prove the query opts out.
    const queryClient = new QueryClient();
    const screenshot = Buffer.from('image');

    const first = renderHook(
      () => useGetOcrWithScreenshotQuery('tab-1', screenshot),
      { wrapper: createWrapper(queryClient) }
    );

    await waitFor(() => expect(first.result.current.isSuccess).toBe(true));
    expect(perform).toHaveBeenCalledTimes(1);

    first.unmount();

    const second = renderHook(
      () => useGetOcrWithScreenshotQuery('tab-1', screenshot),
      { wrapper: createWrapper(queryClient) }
    );

    await waitFor(() => expect(second.result.current.isSuccess).toBe(true));
    expect(perform).toHaveBeenCalledTimes(1);
  });

  it('does not retry a failed OCR', async () => {
    const perform = vi.fn().mockRejectedValue(new Error('OCR timed out'));
    window.api = {
      performOcrWithScreenshot: perform,
    } as unknown as Window['api'];

    const queryClient = new QueryClient();
    const screenshot = Buffer.from('image');

    const { result } = renderHook(
      () => useGetOcrWithScreenshotQuery('tab-2', screenshot),
      { wrapper: createWrapper(queryClient) }
    );

    await waitFor(() => expect(result.current.isError).toBe(true));
    expect(perform).toHaveBeenCalledTimes(1);
  });
});
