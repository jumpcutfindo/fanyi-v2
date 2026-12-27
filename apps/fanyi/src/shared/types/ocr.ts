import { DictionaryEntry } from '@shared/types/dictionary';

export type OcrStatus = 'startup' | 'available' | 'unavailable' | 'shutdown';

/** Protocol version required in the sidecar's `model_ready` handshake. */
export const OCR_PROTOCOL_VERSION = 2;
export const OCR_LINE_PREFIX = '@fanyi:';
export const OCR_PROTOCOL_REBUILD_HINT =
  'rebuild the OCR sidecar with `pnpm --filter python-ocr build`';

interface OcrResultItem {
  coordinates: number[][];
  text: string;
  confidence: number;
}

export interface OcrResult {
  results: OcrResultItem[];
  segmented_text: string[];
}

export interface OcrResponse {
  ocrResult: OcrResult;
  translations: DictionaryEntry[];
}

interface IncomingModelReadyPayload {
  action: 'model_ready';
  protocol: number;
}

interface IncomingOcrResultPayload {
  action: 'ocr_result';
  data: OcrResult;
}

interface IncomingErrorPayload {
  action: 'error';
  message: string;
}

export interface IncomingLogPayload {
  type: 'info' | 'warn' | 'error' | 'debug';
  message: string;
}

export type IncomingDataPayload =
  | IncomingModelReadyPayload
  | IncomingOcrResultPayload
  | IncomingErrorPayload;

interface RunOcrCommandPayload {
  action: 'run_ocr';
  image_path: string;
}

interface ExitCommandPayload {
  action: 'exit';
}

interface EntryChangeCommandPayload {
  action: 'entry_change';
  type: 'add' | 'remove';
  entry: string;
}

export type OcrCommandPayload =
  | EntryChangeCommandPayload
  | ExitCommandPayload
  | RunOcrCommandPayload;
