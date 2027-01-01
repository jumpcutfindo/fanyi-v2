import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, renderHook, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { useGetOcrStatusQuery } from './getOcrStatus.query';

import { OcrStatus } from '@shared/types/ocr';

function createWrapper(queryClient: QueryClient) {
  return function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
    );
  };
}

describe('useGetOcrStatusQuery', () => {
  it('updates the cached status from ocr-status-changed events', async () => {
    let statusListener: ((status: OcrStatus) => void) | undefined;
    const unsubscribe = vi.fn();
    const getOcrStatus = vi.fn().mockResolvedValue('startup');
    const onOcrStatusChanged = vi.fn(
      (listener: (status: OcrStatus) => void) => {
        statusListener = listener;
        return unsubscribe;
      }
    );

    window.api = {
      getOcrStatus,
      onOcrStatusChanged,
    } as unknown as Window['api'];

    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });

    const { result, unmount } = renderHook(() => useGetOcrStatusQuery(), {
      wrapper: createWrapper(queryClient),
    });

    await waitFor(() => expect(result.current.data).toBe('startup'));
    expect(getOcrStatus).toHaveBeenCalledTimes(1);

    expect(statusListener).toBeDefined();

    act(() => statusListener?.('available'));

    await waitFor(() => expect(result.current.data).toBe('available'));
    expect(getOcrStatus).toHaveBeenCalledTimes(1);

    unmount();
    expect(unsubscribe).toHaveBeenCalledTimes(1);
  });
});
