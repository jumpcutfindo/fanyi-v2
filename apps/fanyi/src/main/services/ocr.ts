import { execFile, spawn } from 'child_process';
import fs from 'fs';
import type { ChildProcess } from 'node:child_process';
import path from 'node:path';
import Stream from 'node:stream';
import { app } from 'electron';
import { v4 as uuidv4 } from 'uuid';

import {
  IncomingDataPayload,
  IncomingLogPayload,
  OcrCommandPayload,
  OcrResult,
  OcrStatus,
} from '@shared/types/ocr';
import { logger } from '@main/logger';

enum FileDescriptors {
  DATA_OUT = 3,
  DATA_IN = 4,
  LOGS = 5,
}

let pythonOcr: ChildProcess | null;

let logStream: Stream.Readable,
  outgoingDataStream: Stream.Writable,
  incomingDataStream: Stream.Readable;

let ocrStatus: OcrStatus = 'startup';

type OcrStatusListener = (status: OcrStatus) => void;

const ocrStatusListeners = new Set<OcrStatusListener>();

let resolveOcrInitialization: (() => void) | null = null;
let ocrInitialization: Promise<void> | null = null;

const OCR_SHUTDOWN_TIMEOUT_MS = 3000;

// A single OCR request should finish well within this window. It exists so a
// dropped response cannot leave the request promise, its data listener and the
// temp image pending forever.
const OCR_REQUEST_TIMEOUT_MS = 30000;

// The OCR process holds a large model in memory, so it is stopped once it has
// been idle for this long. The next request starts it again transparently.
const IDLE_SHUTDOWN_MS = 15 * 60 * 1000;

let idleShutdownTimer: NodeJS.Timeout | null = null;

// Number of OCR requests currently waiting on a response. The idle timer must
// never stop the process while this is non-zero.
let inFlightOcrRequests = 0;

/**
 * Subscribes to OCR status changes. Returns a function that unsubscribes.
 */
function onOcrStatusChange(listener: OcrStatusListener): () => void {
  ocrStatusListeners.add(listener);

  return () => {
    ocrStatusListeners.delete(listener);
  };
}

function notifyOcrStatus() {
  for (const listener of ocrStatusListeners) {
    try {
      listener(ocrStatus);
    } catch (error) {
      logger.error(`Failed to notify OCR status listener: ${error}`);
    }
  }
}

function setOcrStatus(status: OcrStatus) {
  if (ocrStatus === status) {
    return;
  }

  ocrStatus = status;

  // An available process starts its idle countdown; any other status means
  // there is nothing to stop (yet), so a pending timer is canceled.
  if (status === 'available') {
    scheduleIdleShutdown();
  } else {
    clearIdleShutdownTimer();
  }

  notifyOcrStatus();
}

function clearIdleShutdownTimer() {
  if (idleShutdownTimer) {
    clearTimeout(idleShutdownTimer);
    idleShutdownTimer = null;
  }
}

/**
 * (Re)arms the idle shutdown timer. Starting a request also calls this while
 * the counter is non-zero, which cancels the timer; it is armed again when the
 * last request settles. Using one rule for both keeps the process alive only
 * while it has demand.
 */
function scheduleIdleShutdown() {
  clearIdleShutdownTimer();

  if (ocrStatus !== 'available' || inFlightOcrRequests > 0) {
    return;
  }

  idleShutdownTimer = setTimeout(() => {
    idleShutdownTimer = null;
    void handleIdleShutdown();
  }, IDLE_SHUTDOWN_MS);

  // The idle timer alone must not keep the host process alive.
  idleShutdownTimer.unref?.();
}

/**
 * Stops the OCR process after it has been idle. Async errors are logged here
 * so the timer callback never produces an unhandled rejection.
 */
async function handleIdleShutdown() {
  try {
    // A new request may have started since the timer fired. Let the request's
    // settle path re-arm the timer instead of stopping the process now.
    if (inFlightOcrRequests > 0) {
      scheduleIdleShutdown();
      return;
    }

    logger.info(
      `OCR service idle for ${IDLE_SHUTDOWN_MS} ms, shutting down the process`
    );
    await cleanUpPythonOcr();
  } catch (error) {
    logger.error(`Failed to shut down idle OCR service: ${error}`);
  }
}

/**
 * Resolves once the OCR process has been spawned and its streams are ready.
 * `runOcr` awaits this so requests made before warm-up starts are queued
 * instead of failing.
 */
function waitForOcrInitialization(): Promise<void> {
  if (pythonOcr && incomingDataStream && outgoingDataStream) {
    return Promise.resolve();
  }

  if (!ocrInitialization) {
    ocrInitialization = new Promise((resolve) => {
      resolveOcrInitialization = resolve;
    });
  }

  return ocrInitialization;
}

function getPythonExecutablePath(): string {
  // In development, the executable is in the pyinstaller dist folder
  if (process.env.NODE_ENV === 'development') {
    return path.join(
      process.env.VITE_PUBLIC,
      '..',
      '..',
      'python-ocr',
      'dist',
      'fanyi_ocr'
    );
  }

  // In a packaged app, the executable is in the resources path
  const executableName =
    process.platform === 'win32' ? 'fanyi_ocr.exe' : 'fanyi_ocr';
  return path.join(process.resourcesPath, executableName);
}

function getPythonPublicPath(): string {
  // In development, the dictionary is read from the project public directory.
  if (process.env.NODE_ENV === 'development') {
    return process.env.VITE_PUBLIC;
  }

  // In a packaged app, electron-builder copies the dictionary to the
  // resources directory, outside app.asar, where Python can read it.
  return process.resourcesPath;
}

/**
 * Handles incoming data from the Python OCR process.
 */
function handleIncomingData(data: string | Buffer<ArrayBufferLike>) {
  try {
    const payload = JSON.parse(data.toString('utf-8')) as IncomingDataPayload;

    switch (payload.action) {
      case 'model_ready':
        logger.info('OCR model is ready to be used');
        setOcrStatus('available');
        break;
      case 'ocr_result':
        logger.info('Received OCR result from Python process');
        // Handle OCR result if needed
        break;
      case 'error':
        logger.error(`Error observed in OCR process: ${payload.message}`);
        break;
      default:
        logger.warn(`Unknown action received from OCR process: ${payload}`);
    }
  } catch (e) {
    logger.error(`Failed to parse incoming data: ${e}`);
  }
}

/**
 * Handles incoming log data from the Python OCR process.
 */
function handleIncomingLog(data: string | Buffer<ArrayBufferLike>) {
  const ocrLogger = logger.scope('OCR');

  const lines = data.toString('utf-8').trim().split('\n');

  for (const line of lines) {
    try {
      const payload = JSON.parse(line.trim()) as IncomingLogPayload;

      switch (payload.type) {
        case 'info':
          ocrLogger.info(payload.message);
          break;
        case 'warn':
          ocrLogger.warn(payload.message);
          break;
        case 'error':
          ocrLogger.error(payload.message);
          break;
        case 'debug':
          ocrLogger.debug(payload.message);
          break;
      }
    } catch (e) {
      logger.error(`Failed to parse incoming log data: ${e}`);
    }
  }
}

/**
 * Sends a command to the Python OCR process.
 */
export function sendCommand(command: OcrCommandPayload) {
  if (!outgoingDataStream) {
    throw new Error('Outgoing data stream is not initialized.');
  }

  outgoingDataStream.write(JSON.stringify(command));
  outgoingDataStream.write('\n'); // Newline to signal end of line
}

function initPythonOcr() {
  // Concurrent lazy restarts must not spawn more than one process.
  if (pythonOcr && isProcessRunning(pythonOcr)) {
    return;
  }

  clearIdleShutdownTimer();
  ocrStatus = 'startup';
  notifyOcrStatus();

  const pythonExecutable = getPythonExecutablePath();

  logger.info('Starting python OCR service', pythonExecutable);

  pythonOcr = spawn(pythonExecutable, {
    // Open additional file descriptors for IPC
    stdio: ['inherit', 'inherit', 'inherit', 'pipe', 'pipe', 'pipe'],
    env: {
      ...process.env,
      OCR_PUBLIC_PATH: getPythonPublicPath(),
      // Backwards compatibility for OCR executables built before the
      // OCR_PUBLIC_PATH rename. Both point outside app.asar in packaged builds.
      PUBLIC_PATH: getPythonPublicPath(),
      USER_DATA_PATH: app.getPath('userData'),
      PADDLE_PDX_DISABLE_MODEL_SOURCE_CHECK: '1',
    },
    windowsHide: true, // Hide console window on launch on Windows
    // On POSIX, run in its own process group so the whole tree can be killed.
    detached: process.platform !== 'win32',
  });

  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const streams = pythonOcr.stdio as any;

  // Create streams
  logStream = streams[FileDescriptors.LOGS] as unknown as fs.ReadStream;
  logStream.on('data', handleIncomingLog);

  incomingDataStream = streams[
    FileDescriptors.DATA_IN
  ] as unknown as fs.ReadStream;
  incomingDataStream.on('data', handleIncomingData);

  outgoingDataStream = streams[
    FileDescriptors.DATA_OUT
  ] as unknown as fs.WriteStream;

  // A process-level failure means the service is no longer usable. Errors
  // reported per OCR request are handled in `handleIncomingData` instead and
  // do not mark the whole service unavailable.
  pythonOcr.on('error', (error) => {
    if (ocrStatus === 'shutdown') {
      return;
    }

    logger.error(`Python OCR process error: ${error}`);
    setOcrStatus('unavailable');
  });

  pythonOcr.on('exit', (code, signal) => {
    if (ocrStatus === 'shutdown') {
      return;
    }

    logger.warn(
      `Python OCR process exited unexpectedly (code: ${code}, signal: ${signal})`
    );
    setOcrStatus('unavailable');
  });

  // Wake any OCR request that was queued while the process was starting.
  resolveOcrInitialization?.();
  resolveOcrInitialization = null;
  ocrInitialization = null;
}

function isProcessRunning(proc: ChildProcess): boolean {
  return proc.exitCode === null && proc.signalCode === null;
}

/**
 * Resolves true if the process exits within the timeout, false otherwise.
 */
function waitForExit(proc: ChildProcess, timeoutMs: number): Promise<boolean> {
  if (!isProcessRunning(proc)) {
    return Promise.resolve(true);
  }

  return new Promise((resolve) => {
    const onExit = () => {
      clearTimeout(timer);
      resolve(true);
    };

    const timer = setTimeout(() => {
      proc.removeListener('exit', onExit);
      resolve(false);
    }, timeoutMs);

    proc.once('exit', onExit);
  });
}

/**
 * Kills the OCR process and every child it spawned.
 */
function killProcessTree(proc: ChildProcess): Promise<void> {
  const pid = proc.pid;

  if (!pid || !isProcessRunning(proc)) {
    return Promise.resolve();
  }

  if (process.platform === 'win32') {
    return new Promise((resolve) => {
      execFile('taskkill', ['/pid', String(pid), '/T', '/F'], (error) => {
        if (error) {
          logger.warn(`Failed to kill OCR process tree: ${error.message}`);
        }
        resolve();
      });
    });
  }

  try {
    // Negative pid targets the process group created by `detached: true`.
    process.kill(-pid, 'SIGKILL');
  } catch (error) {
    logger.warn(`Failed to kill OCR process group: ${error}`);
  }

  return Promise.resolve();
}

async function cleanUpPythonOcr(): Promise<void> {
  // Stop the idle timer first so it cannot restart the process mid-shutdown
  // (or after the app quit handler has run).
  clearIdleShutdownTimer();

  const proc = pythonOcr;

  if (!proc) {
    return;
  }

  // Clear the reference immediately so concurrent/re-entrant cleanups are no-ops.
  pythonOcr = null;
  setOcrStatus('shutdown');
  logger.info('Stopping python OCR service...');

  // Ask Python to exit before closing the outgoing stream, otherwise the
  // command never reaches the process.
  if (isProcessRunning(proc)) {
    try {
      sendCommand({ action: 'exit' });
    } catch (error) {
      logger.warn(`Failed to send exit command to OCR process: ${error}`);
    }
  }

  // End the outgoing stream after the write so pending data is flushed.
  outgoingDataStream?.end();
  logStream?.destroy();
  incomingDataStream?.destroy();

  const exitedGracefully = await waitForExit(proc, OCR_SHUTDOWN_TIMEOUT_MS);

  if (!exitedGracefully) {
    logger.info(
      'Python OCR service did not exit gracefully, killing process tree'
    );
    await killProcessTree(proc);
  }
}

function getOcrStatus(): Promise<OcrStatus> {
  return Promise.resolve(ocrStatus);
}

/**
 * Best-effort removal of a request's temp image. Never throws: on Windows the
 * file may still be held open by Python, and a failed cleanup must not mask the
 * request's actual result.
 */
function deleteTempImage(filePath: string) {
  try {
    fs.unlinkSync(filePath);
  } catch (error) {
    const code = (error as NodeJS.ErrnoException).code;

    if (code === 'ENOENT') {
      return;
    }

    logger.warn(`Failed to delete OCR temp image ${filePath}: ${error}`);
  }
}

/**
 * Starts the OCR process on demand after it was shut down or failed. The
 * initial warm-up is still deferred by main, so `startup` without a process
 * means "wait", not "start": requests in that window are queued as before.
 *
 * Returns a promise only when an existing failed process has to be torn down
 * first, so the common path does not add an extra tick before the request is
 * sent.
 */
function ensureOcrRunning(): Promise<void> | null {
  if (ocrStatus !== 'shutdown' && ocrStatus !== 'unavailable') {
    return null;
  }

  // A failed process can still hold its reference and streams. Tear it down
  // before replacing it so its listeners and pipes are released.
  if (pythonOcr) {
    return cleanUpPythonOcr().then(() => {
      initPythonOcr();
    });
  }

  initPythonOcr();
  return null;
}

async function runOcr(imageBuffer: Buffer): Promise<OcrResult> {
  // Warm-up is deferred until after the window is shown. Requests made in the
  // meantime wait for the process instead of failing.
  const restart = ensureOcrRunning();

  if (restart) {
    await restart;
  }

  await waitForOcrInitialization();

  // 1. Ensure the persistent process is running
  if (
    !pythonOcr ||
    pythonOcr.killed ||
    !incomingDataStream ||
    !outgoingDataStream
  ) {
    throw new Error('Python OCR service is not initialized or is closed.');
  }

  const dataStream = incomingDataStream;

  // A request resets the idle countdown. The timer stays canceled until the
  // last in-flight request settles.
  inFlightOcrRequests += 1;
  scheduleIdleShutdown();

  return new Promise((resolve, reject) => {
    let tempFilePath: string | null = null;
    let settled = false;
    let timeout: NodeJS.Timeout | null = null;

    /**
     * Single settle path: clears the timer, removes the request listener
     * exactly once and deletes the temp image before settling the promise.
     */
    function finish(settle: () => void) {
      if (settled) {
        return;
      }

      settled = true;

      if (timeout) {
        clearTimeout(timeout);
        timeout = null;
      }

      dataStream.removeListener('data', onData);

      if (tempFilePath) {
        deleteTempImage(tempFilePath);
      }

      inFlightOcrRequests = Math.max(0, inFlightOcrRequests - 1);
      settle();

      // The process is idle again once the last request settles, so restart
      // the countdown from this point.
      scheduleIdleShutdown();
    }

    // Request-level listener: resolves on a result, rejects on a Python error.
    function onData(data: string | Buffer<ArrayBufferLike>) {
      if (settled) {
        return;
      }

      let payload: IncomingDataPayload;

      try {
        payload = JSON.parse(data.toString('utf-8')) as IncomingDataPayload;
      } catch (error) {
        logger.error(`Failed to parse OCR response: ${error}`);
        return;
      }

      if (payload.action === 'ocr_result') {
        finish(() => resolve(payload.data));
      } else if (payload.action === 'error') {
        finish(() => reject(new Error(payload.message)));
      }
    }

    // Attach listeners for this specific request
    dataStream.on('data', onData);

    timeout = setTimeout(() => {
      finish(() =>
        reject(
          new Error(`OCR request timed out after ${OCR_REQUEST_TIMEOUT_MS} ms`)
        )
      );
    }, OCR_REQUEST_TIMEOUT_MS);

    try {
      const appDataDir = path.join(app.getPath('temp'), 'fanyi');

      // Create folder if not exists
      if (!fs.existsSync(appDataDir)) {
        fs.mkdirSync(appDataDir);
      }

      const tempFileName = `ocr-image_${uuidv4()}.png`;
      tempFilePath = path.join(appDataDir, tempFileName);

      fs.writeFileSync(tempFilePath, imageBuffer);

      logger.debug(`Wrote image to ${tempFilePath}`);

      sendCommand({
        action: 'run_ocr',
        image_path: tempFilePath,
      });
    } catch (err) {
      // Clean up in case of an immediate write error
      finish(() =>
        reject(new Error(`Failed to write to Python process: ${err}`))
      );
    }
  });
}

export {
  initPythonOcr,
  cleanUpPythonOcr,
  getOcrStatus,
  onOcrStatusChange,
  runOcr,
};
