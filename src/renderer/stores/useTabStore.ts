import { Buffer } from 'buffer';
import { v4 as uuidv4 } from 'uuid';
import { create } from 'zustand';

import {
  CustomScreenshotPreset,
  ScreenshotPreset,
} from '@shared/types/screenshot';
import { ocrWithScreenshotQueryKey } from '@renderer/features/translation/queries/getOcrWithScreenshot.query';
import { queryClient } from '@renderer/query';
import { bufferToObjectUrl, revokeObjectUrl } from '@renderer/utils/image.util';

interface BaseTab {
  id: string;
  title: string;
  createdOn: Date;
}

export interface PreviewTab extends BaseTab {
  type: 'preview';
  activePreset: CustomScreenshotPreset | null;
}

export interface TranslationTab extends BaseTab {
  type: 'translation';
  // The bytes feed OCR and clipboard copy; the object URL is a cheap handle for
  // <img src>. Both are created once at add time to avoid re-encoding per render.
  screenshotUrl: string;
  screenshotBuffer: Buffer;
  preset: ScreenshotPreset;
}

export type Tab = PreviewTab | TranslationTab;

type NewTab =
  | Omit<TranslationTab, 'id' | 'createdOn' | 'screenshotUrl'>
  | Omit<PreviewTab, 'id' | 'createdOn'>;

type TabStore = {
  tabs: Tab[];
  activeTab: Tab | null;
  addTab: (tab: NewTab, options?: { setActive?: boolean }) => void;
  removeTab: (tabId: string) => void;
  updateTab: (tab: Tab) => void;
  setActiveTab: (tabId: string) => void;
  isTabActive: (tabId: string) => boolean;
  previewTab: PreviewTab | null;
  setPreviewTab: (
    tab: Omit<PreviewTab, 'id' | 'createdOn'>,
    options?: { setActive?: boolean }
  ) => void;
  updatePreviewPreset: (preset: CustomScreenshotPreset) => void;
};

/**
 * Release everything a tab owns: its object URL and the cached OCR response.
 * Object URLs live until explicitly revoked, so this must run exactly once per
 * translation tab.
 */
function releaseTab(tab: Tab) {
  if (tab.type !== 'translation') {
    return;
  }

  revokeObjectUrl(tab.screenshotUrl);
  queryClient.removeQueries({ queryKey: ocrWithScreenshotQueryKey(tab.id) });
}

export const useTabStore = create<TabStore>((set, get) => ({
  tabs: [],
  activeTab: null,
  addTab: (tab, opts) =>
    set((prev) => {
      const base = { ...tab, id: uuidv4(), createdOn: new Date() };
      const newTab: Tab =
        base.type === 'translation'
          ? {
              ...base,
              // Create the object URL exactly once, when the tab is created,
              // instead of on every render.
              screenshotUrl: bufferToObjectUrl(base.screenshotBuffer),
            }
          : base;

      const tabs = [...prev.tabs, newTab];
      const activeTab = opts?.setActive ? newTab : prev.activeTab;

      return { tabs, activeTab };
    }),
  removeTab: (tabId) =>
    set((prev) => {
      const removedTab =
        prev.tabs.find((tab) => tab.id === tabId) ??
        (prev.previewTab?.id === tabId ? prev.previewTab : null);

      if (removedTab) {
        releaseTab(removedTab);
      }

      const tabs = prev.tabs.filter((tab) => tab.id !== tabId);
      const previewTab = prev.previewTab?.id === tabId ? null : prev.previewTab;

      let newActiveTab = prev.activeTab;

      // Check if current active tab was removed
      if (prev.activeTab?.id === tabId) {
        const currActiveTabIdx = prev.tabs.findIndex((tab) => tab.id === tabId);

        // Switch to the one after
        newActiveTab =
          currActiveTabIdx >= 0 && currActiveTabIdx < tabs.length
            ? tabs[currActiveTabIdx]
            : null;

        // If still null, switch to the one before
        if (!newActiveTab) {
          newActiveTab =
            currActiveTabIdx >= 0 ? tabs[currActiveTabIdx - 1] : null;
        }
      }

      return {
        tabs,
        previewTab,
        activeTab: newActiveTab,
      };
    }),
  updateTab: (tab) =>
    set((prev) => {
      const previousTab = prev.tabs.find((t) => t.id === tab.id);

      if (
        previousTab?.type === 'translation' &&
        tab.type === 'translation' &&
        previousTab.screenshotUrl !== tab.screenshotUrl
      ) {
        revokeObjectUrl(previousTab.screenshotUrl);
      }

      const newTabs = prev.tabs.map((t) => {
        if (t.id === tab.id) {
          return tab;
        }

        return t;
      });

      if (prev.activeTab?.id === tab.id) {
        return { activeTab: tab, tabs: newTabs };
      }

      return { tabs: newTabs };
    }),
  setActiveTab: (tabId) =>
    set((prev) => {
      // Check preview tab
      if (prev.previewTab?.id === tabId) {
        return { activeTab: prev.previewTab };
      }

      const newActiveTab = prev.tabs.find((t) => t.id === tabId);

      return { activeTab: newActiveTab };
    }),
  isTabActive: (tabId) => get().activeTab?.id === tabId,
  previewTab: null,
  setPreviewTab: (tab, opts) => {
    const newPreviewTab = { ...tab, id: uuidv4(), createdOn: new Date() };

    if (opts?.setActive) {
      set({ previewTab: newPreviewTab, activeTab: newPreviewTab });
    }

    set({ previewTab: newPreviewTab });
  },
  updatePreviewPreset: (preset) =>
    set((prev) => {
      if (!prev.previewTab) {
        return prev;
      }

      const previewTab = { ...prev.previewTab, activePreset: preset };
      const activeTab =
        prev.activeTab?.id === prev.previewTab.id ? previewTab : prev.activeTab;

      return { previewTab, activeTab };
    }),
}));
