import { getCurrentWindow } from '@tauri-apps/api/window';
import { Copy, Minus, Square, X } from 'lucide-react';
import { useEffect, useState } from 'react';

import { useGetSystemOsQuery } from '@renderer/features/system/queries/getSystemOs.query';
import { cn } from '@renderer/lib/utils';
import { useNavbarStore } from '@renderer/stores/useNavbarStore';
import { useTabStore } from '@renderer/stores/useTabStore';

const controlButtonClassName =
  'text-sidebar-foreground/75 hover:bg-foreground/10 hover:text-sidebar-foreground focus-visible:bg-foreground/10 focus-visible:text-sidebar-foreground focus-visible:ring-ring inline-flex h-full w-11 items-center justify-center transition-colors focus-visible:ring-2 focus-visible:ring-inset focus-visible:outline-none';

function WindowControls() {
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    const appWindow = getCurrentWindow();
    let disposed = false;
    let unlisten: (() => void) | undefined;

    const syncMaximizedState = async () => {
      const maximized = await appWindow.isMaximized();
      if (!disposed) {
        setIsMaximized(maximized);
      }
    };

    void syncMaximizedState();
    void appWindow
      .onResized(() => {
        void syncMaximizedState();
      })
      .then((stopListening) => {
        if (disposed) {
          stopListening();
        } else {
          unlisten = stopListening;
        }
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const appWindow = getCurrentWindow();

  return (
    <div className="flex h-full shrink-0 items-stretch">
      <button
        type="button"
        aria-label="Minimize"
        className={controlButtonClassName}
        onClick={() => void appWindow.minimize()}
      >
        <Minus className="size-3.5" strokeWidth={1.5} />
      </button>
      <button
        type="button"
        aria-label={isMaximized ? 'Restore' : 'Maximize'}
        className={controlButtonClassName}
        onClick={() => void appWindow.toggleMaximize()}
      >
        {isMaximized ? (
          <Copy className="size-3.5" strokeWidth={1.5} />
        ) : (
          <Square className="size-3.5" strokeWidth={1.5} />
        )}
      </button>
      <button
        type="button"
        aria-label="Close"
        className={cn(
          controlButtonClassName,
          'hover:bg-destructive hover:text-destructive-foreground focus-visible:bg-destructive focus-visible:text-destructive-foreground focus-visible:ring-destructive/30'
        )}
        onClick={() => void appWindow.close()}
      >
        <X className="size-4" strokeWidth={1.5} />
      </button>
    </div>
  );
}

function Titlebar() {
  const currentPage = useNavbarStore((state) => state.navbarState);
  const currentTab = useTabStore((state) => state.activeTab);

  const { data: systemOs } = useGetSystemOsQuery();

  const getHelperText = () => {
    switch (currentPage) {
      case 'screenshot': {
        if (!currentTab) {
          return 'Screenshot';
        }

        switch (currentTab.type) {
          case 'translation':
            return `Translation (${currentTab.preset.name})`;
          case 'preview':
            return `Preview (${currentTab.activePreset?.name})`;
        }

        break;
      }
      case 'dictionaries':
        return 'Dictionaries';
    }
  };

  const isMacintosh = systemOs === 'macos';
  const showWindowControls = systemOs !== undefined && !isMacintosh;

  return (
    <div
      className={cn(
        'bg-sidebar text-sidebar-foreground border-sidebar-border relative flex h-9 flex-row items-center border-b text-xs select-none',
        isMacintosh ? 'flex-row-reverse px-2' : 'flex-row pl-2'
      )}
      data-tauri-drag-region="deep"
    >
      <img
        src="/images/icon.svg"
        alt=""
        className="size-5 shrink-0"
        draggable={false}
      />
      <span className="text-sidebar-foreground/75 min-w-0 grow truncate text-center font-medium">
        {getHelperText()}
      </span>
      {showWindowControls && <WindowControls />}
    </div>
  );
}
export { Titlebar };
