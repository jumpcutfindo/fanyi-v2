import {
  CustomScreenshotPreset,
  ScreenshotSource,
} from '@shared/types/screenshot';

const SCREEN_NOT_FOUND = 'No screen found to capture.';
const WINDOW_NOT_FOUND = 'No window found to capture.';

export function getScreenshotErrorMessage(error: unknown): string {
  if (typeof error === 'string') {
    return error;
  }
  if (error instanceof Error) {
    return error.message;
  }
  return 'The selected screen or window could not be captured.';
}

export function isSourceUnavailableError(error: unknown): boolean {
  const message = getScreenshotErrorMessage(error);
  return (
    message.includes(SCREEN_NOT_FOUND) || message.includes(WINDOW_NOT_FOUND)
  );
}

export function getReplacementSources(
  preset: CustomScreenshotPreset,
  sources: ScreenshotSource[]
): ScreenshotSource[] {
  return sources.filter((source) => source.type === preset.options.type);
}

function legacyScreenIndex(sourceId: string): number | undefined {
  const match = /^screen:(\d+)(?::\d+)?$/.exec(sourceId);
  if (!match) {
    return undefined;
  }
  const index = Number(match[1]);
  return Number.isSafeInteger(index) && index >= 0 ? index : undefined;
}

/**
 * Pick a sensible default replacement for a preset whose saved source is gone.
 * Screens use the legacy display index when one is present in the old source
 * id; otherwise the first currently available source of the same type wins.
 */
export function suggestClosestSource(
  preset: CustomScreenshotPreset,
  sources: ScreenshotSource[]
): ScreenshotSource | undefined {
  const candidates = getReplacementSources(preset, sources);
  if (candidates.length === 0) {
    return undefined;
  }

  const exactMatch = candidates.find(
    (source) => source.id === preset.options.sourceId
  );
  if (exactMatch) {
    return exactMatch;
  }

  if (preset.options.type === 'screen') {
    const index = legacyScreenIndex(preset.options.sourceId);
    if (index !== undefined) {
      return candidates[index] ?? candidates[0];
    }
  }

  return candidates[0];
}
