import { EventEmitter } from 'node:events';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  OCR_PROTOCOL_REBUILD_HINT,
  OcrStatus,
  type OcrResult,
} from '@shared/types/ocr';

const { mockSpawn, mockExecFile, mockUuid, mockGetPath } = vi.hoisted(() => ({
  mockSpawn: vi.fn(),
  mockExecFile: vi.fn(),
  mockUuid: vi.fn(),
  mockGetPath: vi.fn(),
}));

vi.mock('electron', () => ({
  app: {
    getPath: mockGetPath,
  },
}));

vi.mock('child_process', () => ({
  default: {
    spawn: mockSpawn,
    execFile: mockExecFile,
  },
  spawn: mockSpawn,
  execFile: mockExecFile,
}));

vi.mock('uuid', () => ({
  v4: mockUuid,
}));

vi.mock('@main/logger');

type FakeStream = EventEmitter & { destroy: ReturnType<typeof vi.fn> };
type FakeProcess = EventEmitter & {
  pid: number;
  exitCode: number | null;
  signalCode: string | null;
  killed: boolean;
  kill: ReturnType<typeof vi.fn>;
  stdin: { write: ReturnType<typeof vi.fn>; end: ReturnType<typeof vi.fn> };
  stdout: FakeStream;
  stderr: FakeStream;
};

const originalPlatform = process.platform;
const originalResourcesPath = process.resourcesPath;
let tempDir: string;
let proc: FakeProcess;

function createFakeProcess(): FakeProcess {
  const fake = new EventEmitter() as FakeProcess;
  fake.pid = 4321;
  fake.exitCode = null;
  fake.signalCode = null;
  fake.killed = false;
  fake.kill = vi.fn();
  fake.stdin = { write: vi.fn(), end: vi.fn() };
  fake.stdout = Object.assign(new EventEmitter(), { destroy: vi.fn() });
  fake.stderr = Object.assign(new EventEmitter(), { destroy: vi.fn() });
  return fake;
}

function emitSentinel(target: FakeProcess, payload: unknown) {
  target.stdout.emit(
    'data',
    Buffer.from(`@fanyi:${JSON.stringify(payload)}\n`)
  );
}

function sendReady(target: FakeProcess, protocol: number | undefined = 2) {
  emitSentinel(target, { action: 'model_ready', protocol });
}

function sendResult(target: FakeProcess) {
  emitSentinel(target, {
    action: 'ocr_result',
    data: { results: [], segmented_text: [] },
  });
}

function tempImagePath() {
  return path.join(tempDir, 'fanyi', 'ocr-image_mock-uuid.png');
}

function flushAsync() {
  return new Promise<void>((resolve) => setImmediate(resolve));
}

function expectRejection(result: Promise<OcrResult>) {
  return result.then(
    () => {
      throw new Error('expected OCR request to reject');
    },
    (error: unknown) => error as Error
  );
}

async function loadReadyService() {
  const ocr = await import('./ocr');
  ocr.initPythonOcr();
  sendReady(proc);
  return ocr;
}

function spawnSecondProcess() {
  const second = createFakeProcess();
  mockSpawn.mockReturnValueOnce(proc).mockReturnValueOnce(second);
  return second;
}

describe('ocr service', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.resetModules();

    Object.defineProperty(process, 'platform', {
      value: 'win32',
      configurable: true,
    });

    process.env.NODE_ENV = 'development';
    process.env.VITE_PUBLIC = '/mock/public';

    tempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'fanyi-ocr-test-'));
    proc = createFakeProcess();
    mockSpawn.mockReturnValue(proc);
    mockGetPath.mockImplementation((name: string) =>
      name === 'temp' ? tempDir : '/mock/user-data'
    );
    mockUuid.mockReturnValue('mock-uuid');
    mockExecFile.mockImplementation((...args: unknown[]) => {
      const callback = args.at(-1);
      if (typeof callback === 'function') {
        callback(null);
      }
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    fs.rmSync(tempDir, { recursive: true, force: true });
    Object.defineProperty(process, 'platform', {
      value: originalPlatform,
      configurable: true,
    });
    Object.defineProperty(process, 'resourcesPath', {
      value: originalResourcesPath,
      configurable: true,
    });
  });

  it('When cleaning up a running process, then it sends exit before ending stdin', async () => {
    const { initPythonOcr, cleanUpPythonOcr } = await import('./ocr');
    initPythonOcr();

    const cleanup = cleanUpPythonOcr();

    expect(proc.stdin.write).toHaveBeenCalledWith(
      `${JSON.stringify({ action: 'exit' })}\n`
    );
    expect(proc.stdin.write.mock.invocationCallOrder[0]).toBeLessThan(
      proc.stdin.end.mock.invocationCallOrder[0]
    );
    proc.emit('exit', 0, null);
    await cleanup;
    expect(mockExecFile).not.toHaveBeenCalled();
  });

  it('When graceful shutdown exceeds 3 seconds, then it kills the process tree', async () => {
    vi.useFakeTimers();
    const { initPythonOcr, cleanUpPythonOcr } = await import('./ocr');
    initPythonOcr();

    const cleanup = cleanUpPythonOcr();
    await vi.advanceTimersByTimeAsync(2999);

    expect(mockExecFile).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(1);
    await cleanup;

    expect(mockExecFile).toHaveBeenCalledWith(
      'taskkill',
      ['/pid', '4321', '/T', '/F'],
      expect.any(Function)
    );
  });

  it('When sending a command, then it writes newline-delimited JSON to stdin', async () => {
    const { initPythonOcr, sendCommand } = await import('./ocr');
    initPythonOcr();

    sendCommand({ action: 'run_ocr', image_path: '/tmp/image.png' });

    expect(proc.stdin.write).toHaveBeenCalledWith(
      `${JSON.stringify({ action: 'run_ocr', image_path: '/tmp/image.png' })}\n`
    );
  });

  it('When model_ready reports protocol 2, then status moves from startup to available', async () => {
    const { initPythonOcr, onOcrStatusChange } = await import('./ocr');
    const statuses: OcrStatus[] = [];
    onOcrStatusChange((status) => statuses.push(status));

    initPythonOcr();
    sendReady(proc);

    expect(statuses).toEqual(['startup', 'available']);
  });

  it('When model_ready reports an unsupported protocol, then the waiting request rejects with a rebuild hint', async () => {
    const { initPythonOcr, runOcr } = await import('./ocr');
    initPythonOcr();
    const result = runOcr(Buffer.from('image'));
    await flushAsync();

    sendReady(proc, 1);
    const expected = `unsupported OCR sidecar protocol version 1 (expected 2); ${OCR_PROTOCOL_REBUILD_HINT}`;

    await expect(result).rejects.toThrow(expected);
  });

  it('When the sidecar exits before model_ready, then the waiting request rejects with a rebuild hint', async () => {
    const { initPythonOcr, runOcr } = await import('./ocr');
    initPythonOcr();
    const result = runOcr(Buffer.from('image'));
    await flushAsync();

    proc.exitCode = 1;
    proc.emit('exit', 1, null);

    await expect(result).rejects.toThrow(
      `before completing the protocol handshake (code: 1, signal: null); ${OCR_PROTOCOL_REBUILD_HINT}`
    );
  });

  it('When the OCR process exits after startup, then status becomes unavailable', async () => {
    const { onOcrStatusChange } = await loadReadyService();
    const statuses: OcrStatus[] = [];
    onOcrStatusChange((status) => statuses.push(status));

    proc.exitCode = 1;
    proc.emit('exit', 1, null);

    expect(statuses).toEqual(['unavailable']);
  });

  it('When initializing in development, then spawn receives the dev public and user data paths', async () => {
    const { initPythonOcr } = await import('./ocr');
    initPythonOcr();

    expect(mockSpawn).toHaveBeenCalledWith(
      path.join(
        '/mock/public',
        '..',
        '..',
        'python-ocr',
        'dist',
        'fanyi_ocr.exe'
      ),
      expect.objectContaining({
        env: expect.objectContaining({
          OCR_PUBLIC_PATH: '/mock/public',
          PUBLIC_PATH: '/mock/public',
          USER_DATA_PATH: '/mock/user-data',
          PADDLE_PDX_DISABLE_MODEL_SOURCE_CHECK: '1',
        }),
      })
    );
  });

  it('When initializing a packaged app, then spawn uses the resources executable and dictionary path', async () => {
    process.env.NODE_ENV = 'production';
    Object.defineProperty(process, 'resourcesPath', {
      value: '/mock/resources',
      configurable: true,
    });
    const { initPythonOcr } = await import('./ocr');

    initPythonOcr();

    expect(mockSpawn).toHaveBeenCalledWith(
      path.join('/mock/resources', 'fanyi_ocr.exe'),
      expect.objectContaining({
        env: expect.objectContaining({
          OCR_PUBLIC_PATH: '/mock/resources',
          USER_DATA_PATH: '/mock/user-data',
        }),
      })
    );
  });

  it('When a request is queued before initialization, then it waits for model_ready and resolves', async () => {
    const { initPythonOcr, runOcr } = await import('./ocr');
    const result = runOcr(Buffer.from('image'));
    await flushAsync();

    expect(mockSpawn).not.toHaveBeenCalled();

    initPythonOcr();
    sendReady(proc);
    await flushAsync();

    expect(proc.stdin.write).toHaveBeenCalledWith(
      expect.stringContaining('"action":"run_ocr"')
    );

    sendResult(proc);

    await expect(result).resolves.toEqual({
      results: [],
      segmented_text: [],
    });
  });

  it('When OCR succeeds, then it resolves the result and deletes the temp image', async () => {
    const { runOcr } = await loadReadyService();
    const result = runOcr(Buffer.from('image'));
    await flushAsync();
    const imageWasWritten = fs.existsSync(tempImagePath());

    sendResult(proc);

    await expect(result).resolves.toEqual({ results: [], segmented_text: [] });
    expect([imageWasWritten, fs.existsSync(tempImagePath())]).toEqual([
      true,
      false,
    ]);
  });

  it('When an OCR request times out, then it rejects and deletes the temp image', async () => {
    vi.useFakeTimers();
    const { runOcr } = await loadReadyService();
    const result = runOcr(Buffer.from('image'));
    const outcome = expectRejection(result);
    await vi.advanceTimersByTimeAsync(0);
    const imageWasWritten = fs.existsSync(tempImagePath());

    await vi.advanceTimersByTimeAsync(30000);
    const error = await outcome;

    expect(error.message).toBe('OCR request timed out after 30000 ms');
    expect([imageWasWritten, fs.existsSync(tempImagePath())]).toEqual([
      true,
      false,
    ]);
  });

  it('When Python reports an error payload, then the request rejects and cleans up', async () => {
    const { runOcr } = await loadReadyService();
    const result = runOcr(Buffer.from('image'));
    const outcome = expectRejection(result);
    await flushAsync();
    const imageWasWritten = fs.existsSync(tempImagePath());

    emitSentinel(proc, { action: 'error', message: 'Invalid image path' });
    const error = await outcome;

    expect(error.message).toBe('Invalid image path');
    expect([imageWasWritten, fs.existsSync(tempImagePath())]).toEqual([
      true,
      false,
    ]);
  });

  it('When the service is idle for 15 minutes, then it shuts down and sends exit', async () => {
    vi.useFakeTimers();
    const { onOcrStatusChange } = await loadReadyService();
    const statuses: OcrStatus[] = [];
    onOcrStatusChange((status) => statuses.push(status));

    await vi.advanceTimersByTimeAsync(15 * 60 * 1000);

    expect(statuses).toEqual(['shutdown']);
    expect(proc.stdin.write).toHaveBeenCalledWith(
      `${JSON.stringify({ action: 'exit' })}\n`
    );
  });

  it('When a request is in flight, then idle shutdown does not stop the process', async () => {
    vi.useFakeTimers();
    const { runOcr } = await loadReadyService();
    await vi.advanceTimersByTimeAsync(15 * 60 * 1000 - 1000);

    const result = runOcr(Buffer.from('image'));
    await vi.advanceTimersByTimeAsync(2000);

    expect(proc.stdin.write).not.toHaveBeenCalledWith(
      `${JSON.stringify({ action: 'exit' })}\n`
    );

    sendResult(proc);

    await expect(result).resolves.toEqual({ results: [], segmented_text: [] });
  });

  it('When a request arrives after idle shutdown, then a new process starts and serves it', async () => {
    vi.useFakeTimers();
    const secondProc = spawnSecondProcess();
    const { runOcr } = await loadReadyService();
    await vi.advanceTimersByTimeAsync(15 * 60 * 1000);

    const result = runOcr(Buffer.from('image'));
    await vi.advanceTimersByTimeAsync(0);
    sendReady(secondProc);
    await vi.advanceTimersByTimeAsync(0);
    sendResult(secondProc);

    await expect(result).resolves.toEqual({ results: [], segmented_text: [] });
  });
});
