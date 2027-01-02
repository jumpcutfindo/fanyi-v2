import dayjs from 'dayjs';
import { X } from 'lucide-react';
import { useMemo, useState } from 'react';

import { useGetUserPreferences } from '@shared/queries/getUserPreferences.query';
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuTrigger,
} from '@renderer/components/ui/ContextMenu';
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '@renderer/components/ui/Tooltip';
import { cn } from '@renderer/lib/utils';
import { useScreenshotStore } from '@renderer/stores/useScreenshotStore';
import { Tab, useTabStore } from '@renderer/stores/useTabStore';

export function TabList() {
  const sidebarState = useScreenshotStore((state) => state.sidebarState);

  const tabs = useTabStore((state) => state.tabs);
  const previewTab = useTabStore((state) => state.previewTab);

  const activeTab = useTabStore((state) => state.activeTab);
  const setActiveTab = useTabStore((state) => state.setActiveTab);
  const removeTab = useTabStore((state) => state.removeTab);

  const allTabs = useMemo(
    () => [...tabs, ...(previewTab ? [previewTab] : [])],
    [tabs, previewTab]
  );

  const { data: preferences } = useGetUserPreferences();

  const tabListClass = preferences?.isWrapTabs
    ? 'divide-border grid grid-cols-5 divide-x-1 divide-y-1 divide-solid lg:grid-cols-7 xl:grid-cols-10'
    : 'flex flex-row overflow-x-scroll no-scrollbar';

  const tabClass = preferences?.isWrapTabs
    ? 'w-full'
    : 'lg:min-w-48 sm:min-w-32';

  return (
    <div className={cn(tabListClass, 'bg-muted dark:bg-background border-b')}>
      {allTabs.map((tab, index) => (
        <TabItem
          key={tab.id}
          className={tabClass}
          tabIndex={index}
          tabCount={allTabs.length}
          tab={tab}
          isActive={activeTab?.id === tab.id}
          handleSelect={() => setActiveTab(tab.id)}
          handleClose={() => removeTab(tab.id)}
          disabled={sidebarState.state === 'editor'}
          contextMenu={{
            enabled: true,
            handleCloseOthers: () => {
              allTabs.slice(0, index).forEach((tab) => removeTab(tab.id));
              allTabs.slice(index + 1).forEach((tab) => removeTab(tab.id));
            },
            handleCloseLeft: () => {
              allTabs.slice(0, index).forEach((tab) => removeTab(tab.id));
            },
            handleCloseRight: () => {
              allTabs.slice(index + 1).forEach((tab) => removeTab(tab.id));
            },
            handleCloseAll: () => {
              allTabs.forEach((tab) => removeTab(tab.id));
            },
          }}
        />
      ))}
    </div>
  );
}

export interface TabItemProps {
  tab: Tab;
  tabIndex: number;
  tabCount: number;
  isActive: boolean;
  isPreview?: boolean;
  contextMenu:
    | {
        enabled: false;
      }
    | {
        enabled: true;
        handleCloseOthers: () => void;
        handleCloseLeft: () => void;
        handleCloseRight: () => void;
        handleCloseAll: () => void;
      };
  handleSelect: () => void;
  handleClose: () => void;
  disabled?: boolean;
  className?: string;
}

export function TabItem({
  tab,
  tabIndex,
  tabCount,
  isActive,
  isPreview,
  contextMenu,
  handleSelect,
  handleClose,
  disabled,
  className,
}: TabItemProps) {
  const [isFocused, setIsFocused] = useState(false);

  return (
    <ContextMenu>
      <Tooltip>
        <TooltipTrigger asChild>
          <ContextMenuTrigger asChild disabled={!contextMenu.enabled}>
            <div className={cn('group relative h-8', className)}>
              <button
                type="button"
                className={cn(
                  'focus-visible:ring-ring flex h-8 w-full items-center truncate border-b-2 px-2.5 text-left text-sm transition-colors outline-none focus-visible:ring-2 focus-visible:ring-inset',
                  disabled ? 'cursor-not-allowed' : 'cursor-pointer',
                  disabled && !isPreview ? 'opacity-40' : '',
                  isActive
                    ? 'border-b-primary bg-card text-foreground dark:bg-muted'
                    : 'text-muted-foreground hover:bg-accent/60 hover:text-foreground border-b-transparent'
                )}
                onClick={handleSelect}
                disabled={disabled}
                onFocus={() => setIsFocused(true)}
                onBlur={() => setIsFocused(false)}
              >
                <span
                  className={cn(
                    'max-w-[90%] truncate',
                    isPreview ? 'italic' : ''
                  )}
                >
                  {tab.title}
                </span>
              </button>

              {!disabled ? (
                <button
                  type="button"
                  aria-label={`Close ${tab.title}`}
                  className={cn(
                    'text-muted-foreground hover:bg-accent hover:text-accent-foreground focus-visible:ring-ring absolute top-1/2 right-1.5 -translate-y-1/2 cursor-pointer rounded-md p-0.5 opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100 focus-visible:ring-2 focus-visible:outline-none',
                    isFocused ? 'opacity-100' : ''
                  )}
                  onClick={handleClose}
                >
                  <X className="size-3.5" />
                </button>
              ) : null}
            </div>
          </ContextMenuTrigger>
        </TooltipTrigger>
        <TooltipContent className="flex flex-col">
          <span className="font-bold">{tab.title}</span>
          <span>
            Generated at {dayjs(tab.createdOn).format('YYYY-MM-DD HH:mm')}
          </span>
        </TooltipContent>
      </Tooltip>
      {contextMenu.enabled ? (
        <ContextMenuContent className="w-52">
          <ContextMenuItem onSelect={handleClose}>Close</ContextMenuItem>
          <ContextMenuItem
            onSelect={contextMenu.handleCloseOthers}
            disabled={tabCount <= 1}
          >
            Close Others
          </ContextMenuItem>

          <ContextMenuItem
            onSelect={contextMenu.handleCloseLeft}
            disabled={tabIndex === 0}
          >
            Close to the Left
          </ContextMenuItem>
          <ContextMenuItem
            onSelect={contextMenu.handleCloseRight}
            disabled={tabIndex === tabCount - 1}
          >
            Close to the Right
          </ContextMenuItem>

          <ContextMenuItem onSelect={contextMenu.handleCloseAll}>
            Close All
          </ContextMenuItem>
        </ContextMenuContent>
      ) : null}
    </ContextMenu>
  );
}
