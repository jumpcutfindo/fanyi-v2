export type ScreenshotSourceType = 'screen' | 'window';

export enum ScreenshotErrorCode {
  ScreenUnavailable = 'screen_unavailable',
  WindowUnavailable = 'window_unavailable',
  InvalidCrop = 'invalid_crop',
  CaptureFailed = 'capture_failed',
  EncodeFailed = 'encode_failed',
  TaskFailed = 'task_failed',
}

export interface ScreenshotError {
  code: ScreenshotErrorCode;
  message: string;
}

export interface ScreenshotSource {
  type: ScreenshotSourceType;
  id: string;
  name: string;
  size: {
    width: number;
    height: number;
  };
}

export type ScreenshotOptions = {
  type: 'screen' | 'window';
  sourceId: string;
  crop?: {
    x: number;
    y: number;
    width: number;
    height: number;
  };
};

interface BaseScreenshotPreset {
  id: string;
  name: string;
  description: string;
}

interface TemporaryScreenshotPreset extends BaseScreenshotPreset {
  type: 'temporary';
}

export interface CustomScreenshotPreset extends BaseScreenshotPreset {
  type: 'custom';
  options: ScreenshotOptions;
  keybind?: string;
}

export type ScreenshotPreset =
  | TemporaryScreenshotPreset
  | CustomScreenshotPreset;

export type AddScreenshotPresetPayload = Omit<CustomScreenshotPreset, 'id'>;

export interface TriggerScreenshotWithPresetPayload {
  presetId: string;
  token: string;
}
