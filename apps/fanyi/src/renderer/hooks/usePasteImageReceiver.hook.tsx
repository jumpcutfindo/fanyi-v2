import { Buffer } from 'buffer';
import { useEffect } from 'react';
import { v4 as uuidv4 } from 'uuid';

import { useScreenshotStore } from '@renderer/stores/useScreenshotStore';
import { useTabStore } from '@renderer/stores/useTabStore';
import { blobToBuffer } from '@renderer/utils/image.util';

export function usePasteImageReceiver() {
  const addTab = useTabStore((state) => state.addTab);
  const sidebarState = useScreenshotStore((state) => state.sidebarState);

  const canProcess = () => sidebarState.state !== 'editor';

  const addImageTab = (
    screenshotBuffer: Buffer,
    title: string = 'Pasted Screenshot'
  ) => {
    addTab(
      {
        type: 'translation',
        title,
        preset: {
          id: uuidv4(),
          type: 'temporary',
          name: title,
          description: new Date().toLocaleString(),
        },
        screenshotBuffer,
      },
      { setActive: true }
    );
  };

  const handlePaste = async (event: KeyboardEvent) => {
    // Check for Ctrl + V
    const isPaste = event.key === 'v' && (event.ctrlKey || event.metaKey); // metaKey for macOS

    if (isPaste && canProcess()) {
      event.preventDefault();

      try {
        const clipboardItems = await navigator.clipboard.read();

        for (const clipboardItem of clipboardItems) {
          if (clipboardItem.types.includes('image/png')) {
            const blob = await clipboardItem.getType('image/png');
            const screenshotBuffer = await blobToBuffer(blob);

            addImageTab(screenshotBuffer, 'Pasted Screenshot');
          }
        }
      } catch (error) {
        console.error('Failed to read clipboard contents: ', error);
      }
    }
  };

  const handleDrop = async (event: DragEvent) => {
    event.preventDefault();

    if (!canProcess() || !event.dataTransfer?.files) {
      return;
    }

    try {
      for (const file of Array.from(event.dataTransfer.files)) {
        if (file.type.startsWith('image/')) {
          const screenshotBuffer = await blobToBuffer(file);

          addImageTab(screenshotBuffer, file.name);
        }
      }
    } catch (error) {
      console.error('Failed to read dropped image: ', error);
    }
  };

  useEffect(() => {
    // Add event listeners
    document.addEventListener('keydown', handlePaste);
    document.addEventListener('drop', handleDrop);
    document.addEventListener('dragover', (e) => e.preventDefault()); // This is crucial to allow the drop event

    // Clean up event listeners
    return () => {
      document.removeEventListener('keydown', handlePaste);
      document.removeEventListener('drop', handleDrop);
      document.removeEventListener('dragover', (e) => e.preventDefault());
    };
  }, []);
}
