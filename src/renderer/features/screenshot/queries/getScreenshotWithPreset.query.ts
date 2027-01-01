import { useQuery } from '@tanstack/react-query';

import { CustomScreenshotPreset } from '@shared/types/screenshot';
import { useWindowFocus } from '@renderer/hooks/useWindowFocus.hook';
import { bufferToDataUri } from '@renderer/utils/image.util';

export function useGetScreenshotWithPreset(
  preset: CustomScreenshotPreset | null
) {
  const isWindowFocused = useWindowFocus();

  return useQuery({
    queryKey: ['screenshot-with-preset', preset],
    refetchInterval: () => (isWindowFocused ? 1000 : false),
    retry: false,
    queryFn: async () => {
      if (!preset) {
        throw new Error('Screenshot preset is required');
      }

      const buffer = await window.api.getScreenshotWithPreset(preset);
      return bufferToDataUri(buffer, 'image/png');
    },
    enabled: !!preset,
  });
}
