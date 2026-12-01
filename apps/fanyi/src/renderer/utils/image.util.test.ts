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
  bufferToObjectUrl,
  dataUriToBlob,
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
});
