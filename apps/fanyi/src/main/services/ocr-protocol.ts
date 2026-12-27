import {
  IncomingDataPayload,
  OCR_LINE_PREFIX,
  OCR_PROTOCOL_REBUILD_HINT,
  OCR_PROTOCOL_VERSION,
} from '@shared/types/ocr';

/** Upper bound for one protocol line so native noise cannot grow unbounded. */
export const OCR_MAX_LINE_BYTES = 16 * 1024 * 1024;

export type ParsedProtocolLine =
  | { kind: 'noise' }
  | { kind: 'invalid'; reason: string }
  | { kind: 'message'; payload: IncomingDataPayload };

/**
 * Splits a byte stream into lines (LF or CRLF) and drops oversized lines.
 * UTF-8 decoding happens only on complete lines so split characters survive.
 */
export class LineFramer {
  private parts: Buffer[] = [];
  private length = 0;
  private discarding = false;

  constructor(private readonly maxBytes = OCR_MAX_LINE_BYTES) {}

  push(chunk: Buffer): string[] {
    const lines: string[] = [];
    let segmentStart = 0;

    for (let index = 0; index < chunk.length; index += 1) {
      if (chunk[index] !== 0x0a) {
        continue;
      }

      const segment = chunk.subarray(segmentStart, index);
      segmentStart = index + 1;

      if (this.discarding) {
        this.resetLine();
        continue;
      }

      if (this.length + segment.length > this.maxBytes) {
        this.resetLine();
        continue;
      }

      let line = Buffer.concat([...this.parts, segment]);
      this.resetLine();
      if (line.length > 0 && line[line.length - 1] === 0x0d) {
        line = line.subarray(0, line.length - 1);
      }
      lines.push(line.toString('utf8'));
    }

    this.appendRemainder(chunk.subarray(segmentStart));
    return lines;
  }

  private appendRemainder(remainder: Buffer) {
    if (remainder.length === 0 || this.discarding) {
      return;
    }

    if (this.length + remainder.length > this.maxBytes) {
      this.resetLine();
      this.discarding = true;
      return;
    }

    this.parts.push(Buffer.from(remainder));
    this.length += remainder.length;
  }

  private resetLine() {
    this.parts = [];
    this.length = 0;
    this.discarding = false;
  }
}

/** Only sentinel-prefixed lines are protocol data; everything else is noise. */
export function parseOcrProtocolLine(line: string): ParsedProtocolLine {
  if (!line.startsWith(OCR_LINE_PREFIX)) {
    return { kind: 'noise' };
  }

  try {
    const payload: unknown = JSON.parse(line.slice(OCR_LINE_PREFIX.length));

    if (
      !payload ||
      typeof payload !== 'object' ||
      typeof (payload as { action?: unknown }).action !== 'string'
    ) {
      return { kind: 'invalid', reason: 'missing action' };
    }

    return { kind: 'message', payload: payload as IncomingDataPayload };
  } catch (error) {
    return {
      kind: 'invalid',
      reason: error instanceof Error ? error.message : String(error),
    };
  }
}

/** Clear action message for an outdated or malformed protocol handshake. */
export function protocolMismatchMessage(reported: unknown): string {
  if (typeof reported !== 'number') {
    return `OCR sidecar did not report a protocol version; ${OCR_PROTOCOL_REBUILD_HINT}`;
  }

  return `unsupported OCR sidecar protocol version ${reported} (expected ${OCR_PROTOCOL_VERSION}); ${OCR_PROTOCOL_REBUILD_HINT}`;
}
