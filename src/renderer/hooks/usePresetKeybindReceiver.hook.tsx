import { Buffer } from 'buffer';
import { useEffect, useRef } from 'react';
import { toast } from 'sonner';

import { useGetOcrStatusQuery } from '@shared/queries/getOcrStatus.query';
import { useGetScreenshotPresets } from '@renderer/features/screenshot/queries/getScreenshotPresets.query';
import { useTabStore } from '@renderer/stores/useTabStore';

export function usePresetKeybindReceiver() {
  const { data: presets } = useGetScreenshotPresets();
  const { data: ocrStatus } = useGetOcrStatusQuery();

  const addTab = useTabStore((state) => state.addTab);

  const presetsRef = useRef(presets);
  const ocrStatusRef = useRef(ocrStatus);

  // Update the refs whenever presets or ocrStatus change
  useEffect(() => {
    presetsRef.current = presets;
    ocrStatusRef.current = ocrStatus;
  }, [presets, ocrStatus]);

  // Setup listener to handle events triggered by keybind presses
  useEffect(() => {
    let disposed = false;

    const unsubscribe = window.api.onTriggerScreenshotWithPreset(
      async ({ presetId, token }) => {
        try {
          const bytes = await window.api.takeTriggeredScreenshot(token);
          if (disposed) {
            return;
          }

          const preset = presetsRef.current?.find((p) => p.id === presetId);
          if (!preset) {
            toast.error('Preset not found for triggered screenshot');
            return;
          }

          if (!ocrStatusRef.current) {
            toast.error('OCR is not ready yet');
          }

          addTab(
            {
              type: 'translation',
              title: preset.name,
              preset,
              screenshotBuffer: toBuffer(bytes),
            },
            { setActive: true }
          );
        } catch {
          if (!disposed) {
            toast.error('Failed to load the triggered screenshot');
          }
        }
      }
    );

    return () => {
      disposed = true;
      unsubscribe();
    };
  }, [addTab]);
}

function toBuffer(bytes: Buffer | Uint8Array | ArrayBuffer): Buffer {
  if (bytes instanceof ArrayBuffer) {
    return Buffer.from(new Uint8Array(bytes));
  }
  return Buffer.from(bytes);
}
