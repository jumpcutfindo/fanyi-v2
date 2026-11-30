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

/**
 * Emits to the process-level data handler rather than a request handler. Used
 * when a request is still in flight but a status payload must be delivered.
 */
function emitGeneralData(
  target: ReturnType<typeof createProcess>,
  payload: unknown
) {
  const dataHandlers = target.stdio[4].on.mock.calls.filter(
    ([event]: [string]) => event === 'data'
  );

  dataHandlers[0]?.[1](JSON.stringify(payload));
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

  describe('Python public path', () => {
    it('passes VITE_PUBLIC as OCR_PUBLIC_PATH in development', async () => {
      const { initPythonOcr } = await import('./ocr');

      initPythonOcr();

      expect(mockSpawn).toHaveBeenCalledWith(
        expect.any(String),
        expect.objectContaining({
          env: expect.objectContaining({
            OCR_PUBLIC_PATH: '/mock/public',
          }),
        })
      );
    });

    it('passes resourcesPath as OCR_PUBLIC_PATH in a packaged app', async () => {
      const originalResourcesPath = process.resourcesPath;

      Object.defineProperty(process, 'resourcesPath', {
        value: '/mock/resources',
        configurable: true,
      });
      process.env.NODE_ENV = 'production';

      try {
        const { initPythonOcr } = await import('./ocr');

        initPythonOcr();

        expect(mockSpawn).toHaveBeenCalledWith(
          path.join('/mock/resources', 'fanyi_ocr.exe'),
          expect.objectContaining({
            env: expect.objectContaining({
              OCR_PUBLIC_PATH: '/mock/resources',
            }),
          })
        );
      } finally {
        Object.defineProperty(process, 'resourcesPath', {
          value: originalResourcesPath,
          configurable: true,
        });
      }
    });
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

  describe('idle shutdown', () => {
    const IDLE_SHUTDOWN_MS = 15 * 60 * 1000;

    /**
     * Completes an idle shutdown whose process never exits by advancing the
     * graceful-exit timeout, so the cleanup promise can settle.
     */
    async function finishIdleShutdown() {
      await vi.advanceTimersByTimeAsync(IDLE_SHUTDOWN_MS);
      await vi.advanceTimersByTimeAsync(3000);
    }

    it('shuts down the process after the idle timeout', async () => {
      vi.useFakeTimers();
      const { initPythonOcr, onOcrStatusChange } = await import('./ocr');

      const statuses: OcrStatus[] = [];
      onOcrStatusChange((status) => statuses.push(status));

      initPythonOcr();
      emitIncomingData(proc, { action: 'model_ready' });

      expect(statuses).toEqual(['startup', 'available']);

      await vi.advanceTimersByTimeAsync(IDLE_SHUTDOWN_MS - 1);
      expect(statuses).toEqual(['startup', 'available']);

      await vi.advanceTimersByTimeAsync(1);

      expect(statuses).toEqual(['startup', 'available', 'shutdown']);
      expect(proc.stdio[3].write).toHaveBeenCalledWith(
        JSON.stringify({ action: 'exit' })
      );

      await vi.advanceTimersByTimeAsync(3000);
      expect(mockExecFile).toHaveBeenCalledWith(
        'taskkill',
        ['/pid', '4321', '/T', '/F'],
        expect.any(Function)
      );
    });

    it('does not shut down while a request is in flight', async () => {
      vi.useFakeTimers();
      const { initPythonOcr, onOcrStatusChange, runOcr } = await import(
        './ocr'
      );

      const statuses: OcrStatus[] = [];
      onOcrStatusChange((status) => statuses.push(status));

      initPythonOcr();
      emitIncomingData(proc, { action: 'model_ready' });

      // Start the request just before the original idle deadline.
      await vi.advanceTimersByTimeAsync(IDLE_SHUTDOWN_MS - 1000);

      const resultPromise = runOcr(Buffer.from('image'));
      await vi.advanceTimersByTimeAsync(0);

      expect(proc.stdio[3].write).toHaveBeenCalledWith(
        expect.stringContaining('"action":"run_ocr"')
      );

      // Move past the deadline the timer had before the request started.
      await vi.advanceTimersByTimeAsync(2000);
      expect(statuses).toEqual(['startup', 'available']);
      expect(proc.stdio[3].write).not.toHaveBeenCalledWith(
        JSON.stringify({ action: 'exit' })
      );

      emitIncomingData(proc, {
        action: 'ocr_result',
        data: { results: [], segmented_text: [] },
      });
      await expect(resultPromise).resolves.toEqual({
        results: [],
        segmented_text: [],
      });

      // The settle path arms the timer again from the moment the last request
      // finished, so the process can still shut down later.
      await vi.advanceTimersByTimeAsync(IDLE_SHUTDOWN_MS - 1);
      expect(statuses).toEqual(['startup', 'available']);

      await vi.advanceTimersByTimeAsync(1);
      expect(statuses).toEqual(['startup', 'available', 'shutdown']);
    });

    it('resets the idle timer when an OCR request starts', async () => {
      vi.useFakeTimers();
      const { initPythonOcr, onOcrStatusChange, runOcr } = await import(
        './ocr'
      );

      const statuses: OcrStatus[] = [];
      onOcrStatusChange((status) => statuses.push(status));

      initPythonOcr();
      emitIncomingData(proc, { action: 'model_ready' });

      // Spend most of the idle window, then make a request.
      await vi.advanceTimersByTimeAsync(IDLE_SHUTDOWN_MS - 5 * 60 * 1000);

      const resultPromise = runOcr(Buffer.from('image'));
      await vi.advanceTimersByTimeAsync(0);

      emitIncomingData(proc, {
        action: 'ocr_result',
        data: { results: [], segmented_text: [] },
      });
      await expect(resultPromise).resolves.toEqual({
        results: [],
        segmented_text: [],
      });

      // The original deadline has passed, but the request restarted it.
      await vi.advanceTimersByTimeAsync(IDLE_SHUTDOWN_MS - 1);
      expect(statuses).toEqual(['startup', 'available']);

      await vi.advanceTimersByTimeAsync(1);
      expect(statuses).toEqual(['startup', 'available', 'shutdown']);
    });

    it('restarts the process and sends the request after shutdown', async () => {
      vi.useFakeTimers();
      const secondProc = createProcess();
      mockSpawn.mockReturnValueOnce(proc).mockReturnValueOnce(secondProc);

      const { initPythonOcr, runOcr } = await import('./ocr');

      initPythonOcr();
      emitIncomingData(proc, { action: 'model_ready' });

      await finishIdleShutdown();
      expect(mockSpawn).toHaveBeenCalledTimes(1);

      const resultPromise = runOcr(Buffer.from('image'));
      await vi.advanceTimersByTimeAsync(0);

      expect(mockSpawn).toHaveBeenCalledTimes(2);
      expect(secondProc.stdio[3].write).toHaveBeenCalledWith(
        expect.stringContaining('"action":"run_ocr"')
      );

      emitIncomingData(secondProc, {
        action: 'ocr_result',
        data: { results: [], segmented_text: [] },
      });
      await expect(resultPromise).resolves.toEqual({
        results: [],
        segmented_text: [],
      });
    });

    it('emits shutdown, startup then available when restarting', async () => {
      vi.useFakeTimers();
      const secondProc = createProcess();
      mockSpawn.mockReturnValueOnce(proc).mockReturnValueOnce(secondProc);

      const { initPythonOcr, onOcrStatusChange, runOcr } = await import(
        './ocr'
      );

      const statuses: OcrStatus[] = [];
      onOcrStatusChange((status) => statuses.push(status));

      initPythonOcr();
      emitIncomingData(proc, { action: 'model_ready' });
      expect(statuses).toEqual(['startup', 'available']);

      await finishIdleShutdown();
      expect(statuses).toEqual(['startup', 'available', 'shutdown']);

      const resultPromise = runOcr(Buffer.from('image'));
      await vi.advanceTimersByTimeAsync(0);
      expect(statuses).toEqual(['startup', 'available', 'shutdown', 'startup']);

      emitIncomingData(secondProc, {
        action: 'ocr_result',
        data: { results: [], segmented_text: [] },
      });
      await expect(resultPromise).resolves.toEqual({
        results: [],
        segmented_text: [],
      });

      emitGeneralData(secondProc, { action: 'model_ready' });
      expect(statuses).toEqual([
        'startup',
        'available',
        'shutdown',
        'startup',
        'available',
      ]);
    });

    it('stops the idle timer when cleanup runs', async () => {
      vi.useFakeTimers();
      const { initPythonOcr, cleanUpPythonOcr } = await import('./ocr');

      initPythonOcr();
      emitIncomingData(proc, { action: 'model_ready' });

      const cleanup = cleanUpPythonOcr();
      proc.emit('exit', 0, null);
      await cleanup;

      // A timer left armed would spawn a fresh process after quitting.
      await vi.advanceTimersByTimeAsync(IDLE_SHUTDOWN_MS);

      expect(mockSpawn).toHaveBeenCalledTimes(1);
      expect(proc.stdio[3].write).not.toHaveBeenCalledWith(
        expect.stringContaining('"action":"run_ocr"')
      );
    });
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
