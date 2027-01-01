import { useQuery } from '@tanstack/react-query';

export function useGetScreenshotSources(enabled = true) {
  return useQuery({
    queryKey: ['screenshot-sources'],
    queryFn: () => window.api.getScreenshotSources(),
    enabled,
  });
}
