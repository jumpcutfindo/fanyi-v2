import { useMutation, useQueryClient } from '@tanstack/react-query';

import { CustomScreenshotPreset } from '@shared/types/screenshot';

export function useUpdateScreenshotPresetMutation() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (preset: CustomScreenshotPreset) => {
      return window.api.updateScreenshotPreset(preset);
    },
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ['screenshot-presets'] });
    },
  });
}
