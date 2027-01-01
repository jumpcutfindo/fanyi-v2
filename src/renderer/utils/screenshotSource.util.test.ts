import { describe, expect, it } from 'vitest';
import {
  getReplacementSources,
  getScreenshotErrorMessage,
  isScreenshotError,
  isSourceUnavailableError,
  suggestClosestSource,
} from './screenshotSource.util';

import {
  CustomScreenshotPreset,
  ScreenshotErrorCode,
  ScreenshotSource,
} from '@shared/types/screenshot';

const screenSources: ScreenshotSource[] = [
  {
    type: 'screen',
    id: 'screen:name:\\\\.\\DISPLAY1',
    name: 'Primary Display',
    size: { width: 2560, height: 1440 },
  },
  {
    type: 'screen',
    id: 'screen:name:\\\\.\\DISPLAY2',
    name: 'Secondary Display',
    size: { width: 1920, height: 1080 },
  },
];

const windowSources: ScreenshotSource[] = [
  {
    type: 'window',
    id: 'window:123',
    name: 'Editor',
    size: { width: 1200, height: 800 },
  },
];

function screenPreset(sourceId: string): CustomScreenshotPreset {
  return {
    id: 'preset-1',
    name: 'Screen preset',
    description: '',
    type: 'custom',
    options: { type: 'screen', sourceId },
  };
}

function windowPreset(sourceId: string): CustomScreenshotPreset {
  return {
    id: 'preset-2',
    name: 'Window preset',
    description: '',
    type: 'custom',
    options: { type: 'window', sourceId },
  };
}

describe('screenshot source errors', () => {
  it('recognizes missing capture sources by structured error code', () => {
    expect(
      isSourceUnavailableError({
        code: ScreenshotErrorCode.ScreenUnavailable,
        message: 'No screen found to capture.',
      })
    ).toBe(true);
    expect(
      isSourceUnavailableError({
        code: ScreenshotErrorCode.WindowUnavailable,
        message: 'No window found to capture.',
      })
    ).toBe(true);
    expect(
      isSourceUnavailableError({
        code: ScreenshotErrorCode.InvalidCrop,
        message: 'crop rectangle does not intersect the image',
      })
    ).toBe(false);
    expect(isSourceUnavailableError('No screen found to capture.')).toBe(false);
    expect(isSourceUnavailableError(undefined)).toBe(false);
  });

  it('validates the serialized screenshot error shape', () => {
    expect(
      isScreenshotError({
        code: ScreenshotErrorCode.CaptureFailed,
        message: 'failed to capture screen',
      })
    ).toBe(true);
    expect(isScreenshotError({ code: 'unknown_code', message: 'failed' })).toBe(
      false
    );
    expect(isScreenshotError({ code: ScreenshotErrorCode.CaptureFailed })).toBe(
      false
    );
    expect(isScreenshotError('failed to capture screen')).toBe(false);
  });

  it('uses a readable fallback for unknown capture errors', () => {
    expect(
      getScreenshotErrorMessage({
        code: ScreenshotErrorCode.ScreenUnavailable,
        message: 'No screen found to capture.',
      })
    ).toBe('No screen found to capture.');
    expect(getScreenshotErrorMessage('failed to enumerate screens')).toBe(
      'failed to enumerate screens'
    );
    expect(getScreenshotErrorMessage(new Error('capture failed'))).toBe(
      'capture failed'
    );
    expect(getScreenshotErrorMessage({ reason: 'unknown' })).toBe(
      'The selected screen or window could not be captured.'
    );
  });
});

describe('screenshot source replacement', () => {
  it('offers only sources of the preset type', () => {
    const allSources = [...screenSources, ...windowSources];

    expect(
      getReplacementSources(screenPreset('screen:0:0'), allSources)
    ).toEqual(screenSources);
    expect(getReplacementSources(windowPreset('window:1'), allSources)).toEqual(
      windowSources
    );
  });

  it('suggests the source matching a legacy screen index', () => {
    expect(
      suggestClosestSource(screenPreset('screen:0:0'), screenSources)
    ).toEqual(screenSources[0]);
    expect(
      suggestClosestSource(screenPreset('screen:1:0'), screenSources)
    ).toEqual(screenSources[1]);
    expect(
      suggestClosestSource(screenPreset('screen:1'), screenSources)
    ).toEqual(screenSources[1]);
  });

  it('falls back to the first available source for stale or out-of-range ids', () => {
    expect(
      suggestClosestSource(
        screenPreset('screen:name:\\\\.\\DISPLAY9'),
        screenSources
      )
    ).toEqual(screenSources[0]);
    expect(
      suggestClosestSource(screenPreset('screen:8:0'), screenSources)
    ).toEqual(screenSources[0]);
    expect(
      suggestClosestSource(windowPreset('window:4242'), windowSources)
    ).toEqual(windowSources[0]);
  });

  it('keeps an exact current source and returns nothing when no source exists', () => {
    expect(
      suggestClosestSource(
        screenPreset('screen:name:\\\\.\\DISPLAY2'),
        screenSources
      )
    ).toEqual(screenSources[1]);
    expect(
      suggestClosestSource(screenPreset('screen:0:0'), [])
    ).toBeUndefined();
  });
});
