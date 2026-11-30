import { desktopCapturer } from 'electron';

import {
  CustomScreenshotPreset,
  ScreenshotOptions,
  ScreenshotSource,
} from '@shared/types/screenshot';
import { logger } from '@main/logger';

type GetSourcesOptions = Parameters<typeof desktopCapturer.getSources>[0];

// `desktopCapturer.getSources` is expensive and not reentrant-friendly when
// called concurrently. Serialize calls behind a module-level queue so at most
// one enumeration runs at a time. Each call releases the queue when it settles,
// so a rejected call cannot block later ones.
let getSourcesQueue: Promise<void> = Promise.resolve();

async function getSources(options: GetSourcesOptions) {
  const waitFor = getSourcesQueue;

  let release = () => {};
  getSourcesQueue = new Promise<void>((resolve) => {
    release = resolve;
  });

  try {
    await waitFor;
    return await desktopCapturer.getSources(options);
  } finally {
    release();
  }
}

/**
 * Captures a screenshot of the primary screen and returns it as a Buffer.
 * @returns A Promise that resolves with the screenshot data as a Buffer.
 */
async function takeScreenshot(options: ScreenshotOptions): Promise<Buffer> {
  try {
    const sources = await getSources({
      types: [options.type],
      thumbnailSize: { width: 2560, height: 1440 },
    });

    const source = sources.find((s) => s.id === options.sourceId);
    if (!source) {
      throw new Error('No screen found to capture.');
    }

    if (!options.crop) {
      return source.thumbnail.toPNG();
    } else {
      return source.thumbnail.crop(options.crop).toPNG();
    }
  } catch (err) {
    logger.error('Failed to capture screenshot', err);
    throw err;
  }
}

export async function takeScreenshotWithPreset(preset: CustomScreenshotPreset) {
  logger.debug('Taking screenshot with preset', preset);
  return takeScreenshot(preset.options);
}

export async function getScreenshotSources(): Promise<ScreenshotSource[]> {
  const sources = await getSources({
    types: ['screen', 'window'],
    thumbnailSize: { width: 2560, height: 1440 },
  });

  return sources.map((s) => ({
    id: s.id,
    name: s.name,
    type: s.id.includes('window') ? 'window' : 'screen',
    size: {
      width: s.thumbnail.getSize().width,
      height: s.thumbnail.getSize().height,
    },
  }));
}
