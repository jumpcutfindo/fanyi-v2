import { AppWindow, Monitor, Plus } from 'lucide-react';

import { useGetOcrStatusQuery } from '@shared/queries/getOcrStatus.query';
import { CustomScreenshotPreset } from '@shared/types/screenshot';
import { SidebarContent, SidebarHeader } from '@renderer/components/Sidebar';
import { Button } from '@renderer/components/ui/Button';
import { PresetKeybindDisplay } from '@renderer/features/screenshot/components/PresetKeybindDisplay';
import { useGetScreenshotPresets } from '@renderer/features/screenshot/queries/getScreenshotPresets.query';
import { cn } from '@renderer/lib/utils';
import { useScreenshotStore } from '@renderer/stores/useScreenshotStore';
import { useTabStore } from '@renderer/stores/useTabStore';

export function PresetManager() {
  const { data: presets } = useGetScreenshotPresets();
  useGetOcrStatusQuery();

  const previewTab = useTabStore((state) => state.previewTab);
  const setPreviewTab = useTabStore((state) => state.setPreviewTab);

  const setSidebarState = useScreenshotStore((state) => state.setSidebarState);

  return (
    <>
      <SidebarHeader title="Presets">
        <Button
          variant="ghost"
          type="button"
          size="icon"
          onClick={() => {
            setSidebarState({
              state: 'editor',
              options: { mode: 'create' },
            });

            if (!previewTab) {
              setPreviewTab(
                {
                  title: 'Preview',
                  type: 'preview',
                  activePreset: null,
                },
                { setActive: true }
              );
            }
          }}
        >
          <Plus className="size-4" />
        </Button>
      </SidebarHeader>
      <SidebarContent>
        {presets?.length === 0 && (
          <span className="text-muted-foreground w-full text-center text-sm">
            No presets found
          </span>
        )}

        {presets?.map((p) => (
          <PresetItem
            key={p.id}
            preset={p}
            isActive={previewTab?.activePreset?.id === p.id}
            handleSelect={() => {
              setPreviewTab(
                {
                  title: 'Preview',
                  type: 'preview',
                  activePreset: p,
                },
                { setActive: true }
              );
            }}
          />
        ))}
      </SidebarContent>
    </>
  );
}

interface PresetItemProps {
  preset: CustomScreenshotPreset | null;
  isActive?: boolean;
  handleSelect: () => void;
}

function PresetItem({ preset, handleSelect, isActive }: PresetItemProps) {
  if (!preset) return null;

  return (
    <div className="group relative">
      <button
        type="button"
        className={cn(
          'focus-visible:ring-ring flex w-full flex-col gap-2 rounded-md border p-2.5 text-start transition-colors hover:cursor-pointer focus-visible:ring-2 focus-visible:outline-none',
          isActive
            ? 'border-selected-border bg-selected text-selected-foreground hover:bg-selected/80'
            : 'bg-card hover:bg-accent/60'
        )}
        onClick={handleSelect}
      >
        <span className="text-sm">{preset.name}</span>
        <span className="text-muted-foreground flex flex-row items-center gap-2 text-xs">
          {preset.options.type === 'screen' ? (
            <Monitor className="size-4" />
          ) : (
            <AppWindow className="size-4" />
          )}{' '}
          <span>{`${preset.options.type === 'screen' ? 'Screen' : 'Window'} (${preset.options.crop?.width}×${preset.options.crop?.height})`}</span>
        </span>
        <PresetKeybindDisplay keybind={preset.keybind} />
      </button>
    </div>
  );
}
