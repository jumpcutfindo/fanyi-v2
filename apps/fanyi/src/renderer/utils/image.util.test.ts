import { Buffer } from 'buffer';
import {
  afterAll,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import {
  blobToBuffer,
  blobToObjectUrl,
  bufferToBlob,
  bufferToDataUri,
  bufferToObjectUrl,
  dataUriToBlob,
  dataUriToBuffer,
  revokeObjectUrl,
} from './image.util';

const createObjectURL = vi.fn<(blob: Blob) => string>();
const revokeObjectURL = vi.fn<(url: string) => void>();

// jsdom does not implement object URLs, so stub them for these tests.
beforeAll(() => {
  URL.createObjectURL = createObjectURL;
  URL.revokeObjectURL = revokeObjectURL;
});

afterAll(() => {
  delete (URL as unknown as Record<string, unknown>).createObjectURL;
  delete (URL as unknown as Record<string, unknown>).revokeObjectURL;
});

beforeEach(() => {
  createObjectURL.mockReset();
  createObjectURL.mockReturnValue('blob:mock-url');
  revokeObjectURL.mockReset();
});

async function blobText(blob: Blob) {
  return (await blobToBuffer(blob)).toString();
}

describe('image.util', () => {
  it('converts a data URI to a Blob with its MIME type', async () => {
    const blob = dataUriToBlob('data:image/png;base64,aGVsbG8=');

    expect(blob).toBeInstanceOf(Blob);
    expect(blob.type).toBe('image/png');
    expect(await blobText(blob)).toBe('hello');
  });

  it('falls back to image/png when a data URI omits its MIME type', () => {
    const blob = dataUriToBlob('data:;base64,aGVsbG8=');

    expect(blob.type).toBe('image/png');
    expect(blob.size).toBe(5);
  });

  it('converts a buffer to a Blob without base64', async () => {
    const blob = bufferToBlob(Buffer.from('hello'), 'image/jpeg');

    expect(blob.type).toBe('image/jpeg');
    expect(await blobText(blob)).toBe('hello');
  });

  it('round-trips a Blob back to a buffer for the OCR IPC', async () => {
    const buffer = await blobToBuffer(bufferToBlob(Buffer.from('hello')));

    expect(Buffer.isBuffer(buffer)).toBe(true);
    expect(buffer.toString()).toBe('hello');
  });

  it('creates an object URL from a buffer and revokes it', async () => {
    const buffer = Buffer.from('hello');
    const url = bufferToObjectUrl(buffer);

    expect(url).toBe('blob:mock-url');
    expect(createObjectURL).toHaveBeenCalledTimes(1);

    const blob = createObjectURL.mock.calls[0][0];
    expect(blob.type).toBe('image/png');
    expect(await blobText(blob)).toBe('hello');

    revokeObjectUrl(url);
    expect(revokeObjectURL).toHaveBeenCalledWith(url);
  });

  it('creates an object URL from a Blob', () => {
    const blob = new Blob(['hello'], { type: 'image/png' });

    expect(blobToObjectUrl(blob)).toBe('blob:mock-url');
    expect(createObjectURL).toHaveBeenCalledWith(blob);
  });

  it('converts an ArrayBuffer to a data URI', () => {
    const bytes = new Uint8Array([104, 101, 108, 108, 111]).buffer;

    expect(bufferToDataUri(bytes, 'image/png')).toBe(
      'data:image/png;base64,aGVsbG8='
    );
  });

  it('converts an existing Buffer to a data URI', () => {
    expect(bufferToDataUri(Buffer.from('hello'), 'image/png')).toBe(
      'data:image/png;base64,aGVsbG8='
    );
  });

  it('converts only the bytes of a Uint8Array view', () => {
    const backing = new Uint8Array([0, 0, 104, 101, 108, 108, 111, 0, 0]);
    const view = backing.subarray(2, 7);

    expect(bufferToDataUri(view, 'image/png')).toBe(
      'data:image/png;base64,aGVsbG8='
    );
  });

  it('returns an empty data URI for empty buffers', () => {
    expect(bufferToDataUri(new ArrayBuffer(0), 'image/png')).toBe('');
    expect(bufferToDataUri(new Uint8Array(), 'image/png')).toBe('');
    expect(bufferToDataUri(Buffer.alloc(0), 'image/png')).toBe('');
  });

  it('encodes large ArrayBuffer payloads across conversion chunks', () => {
    const bytes = new Uint8Array(70_000);
    for (let index = 0; index < bytes.length; index += 1) {
      bytes[index] = index % 251;
    }

    const dataUri = bufferToDataUri(bytes, 'image/png');
    const decoded = dataUriToBuffer(dataUri);

    expect(dataUri.startsWith('data:image/png;base64,')).toBe(true);
    expect(decoded.equals(Buffer.from(bytes))).toBe(true);
  });
});
