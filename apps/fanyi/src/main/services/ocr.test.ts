/* eslint-disable @typescript-eslint/no-explicit-any */
import { EventEmitter } from 'node:events';
import path from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { OcrStatus } from '@shared/types/ocr';

const { mockSpawn, mockExecFile, mockUuid, mockGetPath, mockUnlink } =
  vi.hoisted(() => ({
    mockSpawn: vi.fn(),
    mockExecFile: vi.fn(),
    mockUuid: vi.fn(),
    mockGetPath: vi.fn(),
    mockUnlink: vi.fn(),
  }));

vi.mock('electron', () => ({
  app: {
    getPath: mockGetPath,
  },
  ipcMain: {
    handle: vi.fn(),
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

vi.mock('fs', () => ({
  default: {
    existsSync: vi.fn(),
    mkdirSync: vi.fn(),
    writeFileSync: vi.fn(),
    unlinkSync: mockUnlink,
  },
}));

vi.mock('uuid', () => ({
  v4: mockUuid,
}));

vi.mock('@main/logger');

function createStream() {
  return {
    on: vi.fn(),
    removeListener: vi.fn(),
    destroy: vi.fn(),
    end: vi.fn(),
    write: vi.fn(),
  };
}

function createProcess() {
  const proc = new EventEmitter() as any;
  proc.pid = 4321;
  proc.exitCode = null;
  proc.signalCode = null;
  proc.killed = false;
  proc.kill = vi.fn();
  proc.stdio = [
    null,
    null,
    null,
    createStream(), // DATA_OUT
    createStream(), // DATA_IN
    createStream(), // LOGS
  ];
  return proc;
}

function emitIncomingData(
  target: ReturnType<typeof createProcess>,
  payload: unknown
) {
  const dataHandlers = target.stdio[4].on.mock.calls.filter(
    ([event]: [string]) => event === 'data'
  );

  // The most recently attached handler is the request-level one when an OCR
  // request is in flight, and the general handler otherwise.
  dataHandlers.at(-1)?.[1](JSON.stringify(payload));
}

const originalPlatform = process.platform;

function tempImagePath() {
  return path.join('/mock/user-data', 'fanyi', 'ocr-image_mock-uuid.png');
}

describe('ocr service', () => {
  let proc: ReturnType<typeof createProcess>;

  beforeEach(() => {
    vi.clearAllMocks();
    vi.resetModules();

    Object.defineProperty(process, 'platform', {
      value: 'win32',
      configurable: true,
    });

    process.env.NODE_ENV = 'development';
    process.env.VITE_PUBLIC = '/mock/public';

    proc = createProcess();
    mockSpawn.mockReturnValue(proc);
    mockGetPath.mockReturnValue('/mock/user-data');
    mockUuid.mockReturnValue('mock-uuid');
    mockExecFile.mockImplementation((...args: any[]) => {
      const callback = args.at(-1);
      if (typeof callback === 'function') {
        callback(null);
      }
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    Object.defineProperty(process, 'platform', {
      value: originalPlatform,
      configurable: true,
    });
  });

  it('sends the exit command before closing the outgoing stream', async () => {
    const { initPythonOcr, cleanUpPythonOcr } = await import('./ocr');

    initPythonOcr();
    const outgoing = proc.stdio[3];

    const cleanup = cleanUpPythonOcr();

    expect(outgoing.write).toHaveBeenCalledWith(
      JSON.stringify({ action: 'exit' })
    );
    expect(outgoing.write).toHaveBeenCalledWith('\n');
    expect(outgoing.write.mock.invocationCallOrder[0]).toBeLessThan(
      outgoing.end.mock.invocationCallOrder[0]
    );

    proc.emit('exit', 0, null);
    await cleanup;

    expect(proc.stdio[5].destroy).toHaveBeenCalled();
    expect(proc.stdio[4].destroy).toHaveBeenCalled();
    expect(mockExecFile).not.toHaveBeenCalled();
  });

  it('waits for the shutdown timeout and then kills the process tree', async () => {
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

  it('does nothing when no process exists', async () => {
    const { cleanUpPythonOcr } = await import('./ocr');

    await expect(cleanUpPythonOcr()).resolves.toBeUndefined();

    expect(mockSpawn).not.toHaveBeenCalled();
    expect(mockExecFile).not.toHaveBeenCalled();
  });

  it('does not signal or kill a process that already exited', async () => {
    const { initPythonOcr, cleanUpPythonOcr } = await import('./ocr');

    initPythonOcr();
    proc.exitCode = 0;

    await expect(cleanUpPythonOcr()).resolves.toBeUndefined();

    expect(proc.stdio[3].write).not.toHaveBeenCalled();
    expect(proc.kill).not.toHaveBeenCalled();
    expect(mockExecFile).not.toHaveBeenCalled();
  });

  it('writes newline-delimited JSON when sending a command', async () => {
    const { initPythonOcr, sendCommand } = await import('./ocr');

    initPythonOcr();
    const outgoing = proc.stdio[3];

    sendCommand({ action: 'run_ocr', image_path: '/tmp/image.png' });

    expect(outgoing.write).toHaveBeenNthCalledWith(
      1,
      JSON.stringify({ action: 'run_ocr', image_path: '/tmp/image.png' })
    );
    expect(outgoing.write).toHaveBeenNthCalledWith(2, '\n');
  });

  it('emits startup then available when the model is ready', async () => {
    const { initPythonOcr, onOcrStatusChange } = await import('./ocr');

    const statuses: OcrStatus[] = [];
    const unsubscribe = onOcrStatusChange((status) => statuses.push(status));

    initPythonOcr();
    expect(statuses).toEqual(['startup']);

    emitIncomingData(proc, { action: 'model_ready' });
    expect(statuses).toEqual(['startup', 'available']);

    unsubscribe();
    proc.emit('error', new Error('ignored'));
    expect(statuses).toEqual(['startup', 'available']);
  });

  it('emits shutdown on cleanup', async () => {
    const { initPythonOcr, cleanUpPythonOcr, onOcrStatusChange } = await import(
      './ocr'
    );

    const statuses: OcrStatus[] = [];
    onOcrStatusChange((status) => statuses.push(status));

    initPythonOcr();
    const cleanup = cleanUpPythonOcr();

    expect(statuses).toEqual(['startup', 'shutdown']);

    proc.emit('exit', 0, null);
    await cleanup;

    // The exit caused by cleanup must not be reported as unavailable.
    expect(statuses).toEqual(['startup', 'shutdown']);
  });

  it('emits unavailable when the OCR process errors', async () => {
    const { initPythonOcr, onOcrStatusChange } = await import('./ocr');

    const statuses: OcrStatus[] = [];
    onOcrStatusChange((status) => statuses.push(status));

    initPythonOcr();
    proc.emit('error', new Error('spawn failed'));

    expect(statuses).toEqual(['startup', 'unavailable']);
  });

  it('emits unavailable when the OCR process exits unexpectedly', async () => {
    const { initPythonOcr, onOcrStatusChange } = await import('./ocr');

    const statuses: OcrStatus[] = [];
    onOcrStatusChange((status) => statuses.push(status));

    initPythonOcr();
    proc.exitCode = 1;
    proc.emit('exit', 1, null);

    expect(statuses).toEqual(['startup', 'unavailable']);
  });

  it('queues an OCR request made before initialization', async () => {
    const { initPythonOcr, runOcr } = await import('./ocr');

    const resultPromise = runOcr(Buffer.from('image'));

    let settled = false;
    resultPromise.then(
      () => {
        settled = true;
      },
      () => {
        settled = true;
      }
    );

    await Promise.resolve();
    expect(mockSpawn).not.toHaveBeenCalled();
    expect(settled).toBe(false);

    initPythonOcr();

    await vi.waitFor(() => {
      expect(proc.stdio[3].write).toHaveBeenCalledWith(
        expect.stringContaining('"action":"run_ocr"')
      );
    });

    emitIncomingData(proc, {
      action: 'ocr_result',
      data: { results: [], segmented_text: [] },
    });

    await expect(resultPromise).resolves.toEqual({
      results: [],
      segmented_text: [],
    });
  });

  it('resolves the OCR result and deletes the temp image', async () => {
    const { initPythonOcr, runOcr } = await import('./ocr');

    initPythonOcr();
    const resultPromise = runOcr(Buffer.from('image'));

    await vi.waitFor(() => {
      expect(proc.stdio[3].write).toHaveBeenCalledWith(
        expect.stringContaining('"action":"run_ocr"')
      );
    });

    emitIncomingData(proc, {
      action: 'ocr_result',
      data: { results: [], segmented_text: [] },
    });

    await expect(resultPromise).resolves.toEqual({
      results: [],
      segmented_text: [],
    });

    expect(mockUnlink).toHaveBeenCalledWith(tempImagePath());
  });

  it('rejects and cleans up when the request times out', async () => {
    vi.useFakeTimers();
    const { initPythonOcr, runOcr } = await import('./ocr');

    initPythonOcr();
    const resultPromise = runOcr(Buffer.from('image'));
    const outcome = resultPromise.catch((error: Error) => error);

    // Let the queued request attach its listener and start the timeout.
    await Promise.resolve();
    expect(proc.stdio[3].write).toHaveBeenCalledWith(
      expect.stringContaining('"action":"run_ocr"')
    );

    await vi.advanceTimersByTimeAsync(30000);

    const error = await outcome;
    expect(error).toBeInstanceOf(Error);
    expect((error as Error).message).toBe(
      'OCR request timed out after 30000 ms'
    );
    expect(proc.stdio[4].removeListener).toHaveBeenCalledTimes(1);
    expect(mockUnlink).toHaveBeenCalledWith(tempImagePath());

    // Late data must be ignored once the request has settled.
    emitIncomingData(proc, {
      action: 'ocr_result',
      data: { results: [], segmented_text: [] },
    });

    expect(proc.stdio[4].removeListener).toHaveBeenCalledTimes(1);
    expect(mockUnlink).toHaveBeenCalledTimes(1);
  });

  it('rejects with the Python error message and deletes the temp image', async () => {
    const { initPythonOcr, runOcr } = await import('./ocr');

    initPythonOcr();
    const resultPromise = runOcr(Buffer.from('image'));

    await vi.waitFor(() => {
      expect(proc.stdio[3].write).toHaveBeenCalledWith(
        expect.stringContaining('"action":"run_ocr"')
      );
    });

    emitIncomingData(proc, {
      action: 'error',
      message: 'OCR failed: could not read image',
    });

    await expect(resultPromise).rejects.toThrow(
      'OCR failed: could not read image'
    );
    expect(proc.stdio[4].removeListener).toHaveBeenCalledTimes(1);
    expect(mockUnlink).toHaveBeenCalledWith(tempImagePath());
  });

  it('removes the request listener exactly once when a request settles', async () => {
    const { initPythonOcr, runOcr } = await import('./ocr');

    initPythonOcr();
    const resultPromise = runOcr(Buffer.from('image'));

    await vi.waitFor(() => {
      expect(proc.stdio[3].write).toHaveBeenCalledWith(
        expect.stringContaining('"action":"run_ocr"')
      );
    });

    emitIncomingData(proc, {
      action: 'ocr_result',
      data: { results: [], segmented_text: [] },
    });

    await expect(resultPromise).resolves.toEqual({
      results: [],
      segmented_text: [],
    });
    expect(proc.stdio[4].removeListener).toHaveBeenCalledTimes(1);

    // A late payload must not settle or clean up the request a second time.
    emitIncomingData(proc, { action: 'error', message: 'late error' });

    expect(proc.stdio[4].removeListener).toHaveBeenCalledTimes(1);
  });
});
