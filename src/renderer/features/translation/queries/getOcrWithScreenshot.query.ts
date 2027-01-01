import type { Buffer } from 'buffer';
import { useQuery } from '@tanstack/react-query';

export const ocrWithScreenshotQueryKey = (id: string) =>
  ['ocr-with-preset', id] as const;

export function useGetOcrWithScreenshotQuery(id: string, screenshot: Buffer) {
  return useQuery({
    queryKey: ocrWithScreenshotQueryKey(id),

    // OCR is the expensive operation, so this query must run at most once per
    // tab: retain the result for the session, never refetch, and never retry a
    // failed OCR. Removing a tab clears its cached result via removeQueries.
    gcTime: Infinity,
    staleTime: Infinity,
    refetchOnMount: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    retry: false,

    queryFn: async () => {
      return await window.api.performOcrWithScreenshot(screenshot);
    },
  });
}
