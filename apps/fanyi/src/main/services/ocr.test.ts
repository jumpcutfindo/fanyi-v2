/* eslint-disable @typescript-eslint/no-explicit-any */
import { EventEmitter } from 'node:events';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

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
  },
}));

vi.mock('uuid', () => ({
  v4: mockUuid,
}));

vi.mock('@main/logger');

function createStream() {
  return {
    on: vi.fn(),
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

const originalPlatform = process.platform;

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
});
