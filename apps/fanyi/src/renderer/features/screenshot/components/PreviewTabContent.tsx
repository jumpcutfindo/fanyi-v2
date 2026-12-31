import { Loader2Icon, Pencil, Play } from 'lucide-react';

import { useGetOcrStatusQuery } from '@shared/queries/getOcrStatus.query';
import { Button } from '@renderer/components/ui/Button';
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '@renderer/components/ui/Tooltip';
import { PresetKeybindDisplay } from '@renderer/features/screenshot/components/PresetKeybindDisplay';
import { useGetScreenshotWithPreset } from '@renderer/features/screenshot/queries/getScreenshotWithPreset.query';
import { cn } from '@renderer/lib/utils';
import { useScreenshotStore } from '@renderer/stores/useScreenshotStore';
import { PreviewTab, useTabStore } from '@renderer/stores/useTabStore';
import { dataUriToBuffer } from '@renderer/utils/image.util';

interface PreviewTabContentProps {
  tab: PreviewTab;
}

export function PreviewTabContent({ tab }: PreviewTabContentProps) {
  const { activePreset: preset } = tab;

  const {
    data: screenshot,
    isPending: isScreenshotPending,
    isError: isScreenshotError,
    error: screenshotError,
    refetch: refetchScreenshot,
  } = useGetScreenshotWithPreset(preset);
  const { data: ocrStatus } = useGetOcrStatusQuery();

  const sidebarState = useScreenshotStore((state) => state.sidebarState);
  const setSidebarState = useScreenshotStore((state) => state.setSidebarState);

  const addTab = useTabStore((state) => state.addTab);

  const showMetadataAndButtons = sidebarState.state !== 'editor';
  const isOcrStarting = ocrStatus === 'startup';
  const screenshotErrorMessage =
    typeof screenshotError === 'string'
      ? screenshotError
      : screenshotError instanceof Error
        ? screenshotError.message
        : 'The selected screen or window could not be captured.';

  // Requests made while OCR is warming up are allowed: `runOcr` waits for the
  // process and the Python side queues commands until `model_ready`. Only a
  // service that is actually unavailable/shutting down disables the action.
  const canRequestOcr =
    Boolean(screenshot) && (ocrStatus === 'available' || isOcrStarting);
  const canEditPreset = Boolean(preset);

  if (!preset) {
    return null;
  }

  return (
    <div className="relative flex h-full w-full flex-col items-center gap-8">
      <div className="flex h-0 grow items-center justify-center">
        {isScreenshotPending ? (
          <Loader2Icon className="animate-spin" />
        ) : isScreenshotError ? (
          <div className="flex max-w-md flex-col items-center gap-3 p-8 text-center">
            <span className="text-destructive font-medium">
              Failed to capture screenshot.
            </span>
            <span className="text-muted-foreground text-sm">
              {screenshotErrorMessage}
            </span>
            <Button
              variant="secondary"
              type="button"
              onClick={() => void refetchScreenshot()}
            >
              Retry capture
            </Button>
            <span className="text-muted-foreground text-xs">
              If the source moved or the display changed, edit the preset to
              select the current screen or window.
            </span>
          </div>
        ) : screenshot ? (
          <img
            src={screenshot}
            loading="lazy"
            decoding="async"
            className={cn('w-full bg-black/20 object-scale-down')}
          />
        ) : null}
      </div>
      {showMetadataAndButtons ? (
        <div className="bg-muted absolute bottom-0 mb-16 flex flex-col gap-4 rounded-xl border p-4 shadow-lg">
          <div className="flex flex-col items-center gap-2 text-center">
            <div className="flex flex-col">
              <h1 className="text-2xl font-semibold">{preset.name}</h1>
              {preset.description ? (
                <span className="text-muted-foreground text-sm">
                  {preset.description}
                </span>
              ) : null}
            </div>

            <span>
              {preset.options.type === 'screen' ? 'Screen' : 'Window'}
              {' • '}
              {preset.options.crop?.width}x{preset.options.crop?.height}
            </span>

            <PresetKeybindDisplay keybind={preset.keybind} />
          </div>
          <div className="flex grow flex-row items-center justify-center gap-4 px-32">
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="secondary"
                  className="group border border-emerald-600 shadow-none hover:bg-emerald-600"
                  onClick={() => {
                    if (!canRequestOcr || !screenshot) {
                      return;
                    }

                    addTab(
                      {
                        type: 'translation',
                        title: preset.name,
                        preset: preset,
                        // Decode once, in the click handler, rather than on
                        // every render inside the tab.
                        screenshotBuffer: dataUriToBuffer(screenshot),
                      },
                      { setActive: true }
                    );
                  }}
                  disabled={!canRequestOcr}
                  type="button"
                >
                  <Play className="group-hover:text-primary-foreground group-hover:fill-primary-foreground fill-emerald-600 text-emerald-600" />
                </Button>
              </TooltipTrigger>
              <TooltipContent side="bottom">
                {isOcrStarting
                  ? 'Execute OCR (starting, will run when ready)'
                  : 'Execute OCR'}
              </TooltipContent>
            </Tooltip>
            <Tooltip>
              <TooltipTrigger asChild>
                <Button
                  variant="secondary"
                  className="group border border-amber-600 shadow-none hover:bg-amber-600"
                  onClick={() =>
                    setSidebarState({
                      state: 'editor',
                      options: { mode: 'edit', initialPreset: preset },
                    })
                  }
                  disabled={!canEditPreset}
                  type="button"
                >
                  <Pencil className="group-hover:text-primary-foreground text-amber-600" />
                </Button>
              </TooltipTrigger>
              <TooltipContent side="bottom">Edit preset</TooltipContent>
            </Tooltip>
          </div>
        </div>
      ) : null}
    </div>
  );
}
