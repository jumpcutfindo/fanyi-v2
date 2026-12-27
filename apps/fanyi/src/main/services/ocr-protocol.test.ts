import { describe, expect, it } from 'vitest';
import {
  LineFramer,
  parseOcrProtocolLine,
  protocolMismatchMessage,
} from './ocr-protocol';

import { OCR_PROTOCOL_REBUILD_HINT } from '@shared/types/ocr';

describe('OCR stdio protocol', () => {
  it('When a line has no sentinel prefix, then it is treated as noise', () => {
    const parsed = parseOcrProtocolLine('native PaddleOCR banner');

    expect(parsed).toEqual({ kind: 'noise' });
  });

  it('When a line has a sentinel payload, then its action is parsed', () => {
    const payload = { action: 'model_ready', protocol: 2 };
    const parsed = parseOcrProtocolLine(`@fanyi:${JSON.stringify(payload)}`);

    expect(parsed).toEqual({ kind: 'message', payload });
  });

  it('When a sentinel line is not valid JSON, then it is reported invalid', () => {
    const parsed = parseOcrProtocolLine('@fanyi:{not json');

    expect(parsed.kind).toBe('invalid');
  });

  it('When a line is split across chunks inside a UTF-8 character, then it decodes completely', () => {
    const framer = new LineFramer();
    const line = '@fanyi:{"action":"error","message":"图片"}';
    const bytes = Buffer.from(`${line}\n`);
    const splitAt = bytes.indexOf(Buffer.from('图')) + 1;

    const lines = [
      ...framer.push(bytes.subarray(0, splitAt)),
      ...framer.push(bytes.subarray(splitAt)),
    ];

    expect(lines).toEqual([line]);
  });

  it('When a line exceeds the size limit, then it is dropped and the next line is kept', () => {
    const framer = new LineFramer(16);
    const lines = framer.push(
      Buffer.from('this line is too long\n@fanyi:ok\n')
    );

    expect(lines).toEqual(['@fanyi:ok']);
  });

  it('When the protocol is missing or outdated, then the error includes the rebuild hint', () => {
    const missing = protocolMismatchMessage(undefined);
    const outdated = protocolMismatchMessage(1);

    expect(missing).toContain(OCR_PROTOCOL_REBUILD_HINT);
    expect(outdated).toBe(
      `unsupported OCR sidecar protocol version 1 (expected 2); ${OCR_PROTOCOL_REBUILD_HINT}`
    );
  });
});
