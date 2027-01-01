import { Buffer } from 'buffer';

const DEFAULT_IMAGE_TYPE = 'image/png';

function base64ToBlob(
  base64: string,
  contentType: string,
  sliceSize = 512
): Blob {
  const byteCharacters = atob(base64);
  const byteArrays = [];

  for (let offset = 0; offset < byteCharacters.length; offset += sliceSize) {
    const slice = byteCharacters.slice(offset, offset + sliceSize);

    const byteNumbers = new Array(slice.length);
    for (let i = 0; i < slice.length; i++) {
      byteNumbers[i] = slice.charCodeAt(i);
    }

    const byteArray = new Uint8Array(byteNumbers);
    byteArrays.push(byteArray);
  }

  return new Blob(byteArrays, { type: contentType });
}

/**
 * Convert a `data:` URI into a Blob, keeping its MIME type. The bytes are
 * decoded exactly once, so this is the right place to turn a captured
 * screenshot into a Blob before creating an object URL for it.
 */
export function dataUriToBlob(dataUri: string): Blob {
  const commaIndex = dataUri.indexOf(',');
  const header = commaIndex === -1 ? '' : dataUri.slice(0, commaIndex);
  const base64 = commaIndex === -1 ? dataUri : dataUri.slice(commaIndex + 1);
  const contentType = /^data:([^;]+)/.exec(header)?.[1] ?? DEFAULT_IMAGE_TYPE;

  return base64ToBlob(base64, contentType);
}

/** Convert raw image bytes into a Blob without going through base64. */
export function bufferToBlob(buffer: Buffer, contentType = DEFAULT_IMAGE_TYPE) {
  if (!buffer || buffer.length === 0) {
    return new Blob([], { type: contentType });
  }

  return new Blob([new Uint8Array(buffer)], { type: contentType });
}

/** Read a Blob's bytes once, so they can be sent over the OCR IPC. */
export function blobToBuffer(blob: Blob): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();

    reader.onloadend = () => {
      if (reader.result instanceof ArrayBuffer) {
        resolve(Buffer.from(reader.result));
      } else {
        reject(new Error('Failed to read Blob as an ArrayBuffer.'));
      }
    };

    reader.onerror = () => {
      reject(new Error('FileReader failed to read the Blob.'));
    };

    reader.readAsArrayBuffer(blob);
  });
}

/**
 * Create an object URL for a Blob. The caller owns the URL and must release
 * it with {@link revokeObjectUrl} when it is no longer needed.
 */
export function blobToObjectUrl(blob: Blob): string {
  return URL.createObjectURL(blob);
}

/**
 * Create an object URL straight from image bytes, avoiding a retained base64
 * copy of the screenshot.
 */
export function bufferToObjectUrl(
  buffer: Buffer,
  contentType = DEFAULT_IMAGE_TYPE
): string {
  return blobToObjectUrl(bufferToBlob(buffer, contentType));
}

/** Release an object URL created by {@link blobToObjectUrl}. */
export function revokeObjectUrl(url: string): void {
  URL.revokeObjectURL(url);
}

export function dataUriToBuffer(dataUri: string) {
  // 1. Split the data URI to get the header and the Base64 string.
  // The split method creates an array, where the first element is the header
  // and the second is the Base64 data. We only need the second element.
  const base64String = dataUri.split(',')[1];

  // 2. Decode from Base64.
  const binaryString = atob(base64String);

  // 3. Convert the binary string to a Buffer.
  const len = binaryString.length;
  const bytes = new Uint8Array(len);
  for (let i = 0; i < len; i++) {
    bytes[i] = binaryString.charCodeAt(i);
  }

  return Buffer.from(bytes);
}

export function bufferToDataUri(
  buffer: ArrayBuffer | Uint8Array,
  mimeType: string
) {
  // Handle case where buffer is null or empty.
  if (!buffer) {
    return '';
  }

  const bytes =
    buffer instanceof ArrayBuffer
      ? new Uint8Array(buffer)
      : new Uint8Array(buffer.buffer, buffer.byteOffset, buffer.byteLength);

  if (bytes.length === 0) {
    return '';
  }

  // Convert in chunks so large screenshots never exceed argument limits or
  // build one code unit at a time.
  const chunkSize = 0x8000;
  const binaryChunks: string[] = [];
  for (let offset = 0; offset < bytes.length; offset += chunkSize) {
    const chunk = bytes.subarray(offset, offset + chunkSize);
    binaryChunks.push(String.fromCharCode(...chunk));
  }

  // Construct the data URI with the provided MIME type.
  return `data:${mimeType};base64,${btoa(binaryChunks.join(''))}`;
}
