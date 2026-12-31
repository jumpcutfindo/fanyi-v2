import { useMutation, useQueryClient } from '@tanstack/react-query';

import { AddScreenshotPresetPayload } from '@shared/types/screenshot';

export function useAddScreenshotPresetMutation() {
  const queryClient = useQueryClient();

  return useMutation({
    mutationFn: (preset: AddScreenshotPresetPayload) => {
      return window.api.addScreenshotPreset(preset);
    },
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ['screenshot-presets'] });
    },
  });
}
