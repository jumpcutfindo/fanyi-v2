import { execFile, spawn } from 'child_process';
import fs from 'fs';
import type { ChildProcess } from 'node:child_process';
import path from 'node:path';
import type Stream from 'node:stream';
import { app } from 'electron';
import { v4 as uuidv4 } from 'uuid';
import {
  LineFramer,
  parseOcrProtocolLine,
  protocolMismatchMessage,
} from './ocr-protocol';

import {
  IncomingLogPayload,
  OCR_PROTOCOL_REBUILD_HINT,
  OCR_PROTOCOL_VERSION,
  OcrCommandPayload,
  OcrResult,
  OcrStatus,
} from '@shared/types/ocr';
import { logger } from '@main/logger';

let pythonOcr: ChildProcess | null = null;
let stdinStream: Stream.Writable | null = null;

let ocrStatus: OcrStatus = 'startup';

type OcrStatusListener = (status: OcrStatus) => void;

const ocrStatusListeners = new Set<OcrStatusListener>();

let resolveOcrInitialization: (() => void) | null = null;
let ocrInitialization: Promise<void> | null = null;

// The model takes a while to load; an old sidecar that never reports the
// protocol version must still fail with a rebuild hint instead of hanging.
const OCR_HANDSHAKE_TIMEOUT_MS = 120000;

const OCR_SHUTDOWN_TIMEOUT_MS = 3000;

// A single OCR request should finish well within this window. It exists so a
// dropped response cannot leave the request promise and the temp image pending
// forever.
const OCR_REQUEST_TIMEOUT_MS = 30000;

// The OCR process holds a large model in memory, so it is stopped once it has
// been idle for this long. The next request starts it again transparently.
const IDLE_SHUTDOWN_MS = 15 * 60 * 1000;

let idleShutdownTimer: NodeJS.Timeout | null = null;

// Number of OCR requests currently waiting on a response. The idle timer must
// never stop the process while this is non-zero.
let inFlightOcrRequests = 0;

let handshakePromise: Promise<void> | null = null;
let resolveHandshake: (() => void) | null = null;
let handshakeSettled = false;
let handshakeError: string | null = null;
let handshakeTimer: NodeJS.Timeout | null = null;

interface ActiveRequest {
  id: number;
  resolve: (result: OcrResult) => void;
  reject: (error: Error) => void;
}

let activeRequest: ActiveRequest | null = null;
let requestSequence = 0;
let requestQueue: Promise<void> = Promise.resolve();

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
  if (pythonOcr && stdinStream) {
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
  const executableName =
    process.platform === 'win32' ? 'fanyi_ocr.exe' : 'fanyi_ocr';

  // In development, the executable is in the pyinstaller dist folder
  if (process.env.NODE_ENV === 'development') {
    return path.join(
      process.env.VITE_PUBLIC,
      '..',
      '..',
      'python-ocr',
      'dist',
      executableName
    );
  }

  // In a packaged app, the executable is in the resources path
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

function clearHandshakeTimer() {
  if (handshakeTimer) {
    clearTimeout(handshakeTimer);
    handshakeTimer = null;
  }
}

function settleHandshake(error: string | null) {
  if (handshakeSettled) {
    return;
  }

  handshakeSettled = true;
  handshakeError = error;
  clearHandshakeTimer();
  resolveHandshake?.();
  resolveHandshake = null;
}

function beginHandshake() {
  clearHandshakeTimer();
  handshakeSettled = false;
  handshakeError = null;
  handshakePromise = new Promise((resolve) => {
    resolveHandshake = resolve;
  });

  handshakeTimer = setTimeout(() => {
    failHandshake(
      `OCR sidecar did not report a supported protocol within ${OCR_HANDSHAKE_TIMEOUT_MS} ms; ${OCR_PROTOCOL_REBUILD_HINT}`
    );
  }, OCR_HANDSHAKE_TIMEOUT_MS);
  handshakeTimer.unref?.();
}

function failHandshake(message: string) {
  if (handshakeSettled) {
    return;
  }

  settleHandshake(message);
  logger.error(message);
  setOcrStatus('unavailable');

  if (pythonOcr) {
    void killProcessTree(pythonOcr);
  }
}

function completeHandshake() {
  if (handshakeSettled) {
    return;
  }

  settleHandshake(null);
  logger.info('OCR model is ready to be used');
  setOcrStatus('available');
}

async function waitForOcrHandshake(): Promise<void> {
  const promise = handshakePromise;

  if (!promise) {
    throw new Error('Python OCR service is not initialized or is closed.');
  }

  await promise;

  if (handshakeError) {
    throw new Error(handshakeError);
  }
}

function rejectActiveRequest(error: Error) {
  activeRequest?.reject(error);
}

function handleProtocolPayload(
  payload: Extract<
    ReturnType<typeof parseOcrProtocolLine>,
    { kind: 'message' }
  >['payload']
) {
  switch (payload.action) {
    case 'model_ready':
      if (payload.protocol !== OCR_PROTOCOL_VERSION) {
        failHandshake(protocolMismatchMessage(payload.protocol));
        return;
      }
      completeHandshake();
      break;
    case 'ocr_result':
      logger.info('Received OCR result from Python process');
      activeRequest?.resolve(payload.data);
      break;
    case 'error':
      logger.error(`Error observed in OCR process: ${payload.message}`);
      rejectActiveRequest(new Error(payload.message));
      break;
    default:
      logger.warn('Unknown action received from OCR process');
  }
}

function handleStdoutLine(line: string) {
  const parsed = parseOcrProtocolLine(line);

  if (parsed.kind === 'noise') {
    return;
  }

  if (parsed.kind === 'invalid') {
    logger.error(`Failed to parse OCR response: ${parsed.reason}`);
    return;
  }

  handleProtocolPayload(parsed.payload);
}

function handleStderrLine(line: string) {
  const trimmed = line.trim();

  if (!trimmed) {
    return;
  }

  const ocrLogger = logger.scope('OCR');

  try {
    const payload = JSON.parse(trimmed) as IncomingLogPayload;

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
      default:
        ocrLogger.warn(trimmed);
    }
  } catch {
    // Native/Python output can appear on stderr; surface it instead of dropping.
    ocrLogger.error(trimmed);
  }
}

/**
 * Sends a command to the Python OCR process.
 */
export function sendCommand(command: OcrCommandPayload) {
  if (!stdinStream) {
    throw new Error('Outgoing data stream is not initialized.');
  }

  stdinStream.write(`${JSON.stringify(command)}\n`);
}

function handleProcessFailure(
  proc: ChildProcess,
  message: string,
  handshakeMessage: string
) {
  if (pythonOcr !== proc || ocrStatus === 'shutdown') {
    return;
  }

  logger.warn(message);

  if (!handshakeSettled) {
    settleHandshake(handshakeMessage);
    logger.error(handshakeMessage);
  }

  setOcrStatus('unavailable');
  rejectActiveRequest(new Error(message));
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

  const proc = spawn(pythonExecutable, {
    // Newline-delimited JSON: commands on stdin, sentinel-prefixed results on
    // stdout, JSON logs on stderr.
    stdio: ['pipe', 'pipe', 'pipe'],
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

  pythonOcr = proc;

  const stdin = proc.stdin;
  const stdout = proc.stdout;
  const stderr = proc.stderr;

  if (!stdin || !stdout || !stderr) {
    const message = 'Failed to open Python OCR process pipes';
    logger.error(message);
    setOcrStatus('unavailable');
    return;
  }

  stdinStream = stdin;
  beginHandshake();

  const stdoutFramer = new LineFramer();
  const stderrFramer = new LineFramer();

  stdout.on('data', (chunk: Buffer | string) => {
    if (pythonOcr !== proc) {
      return;
    }

    const buffer = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
    for (const line of stdoutFramer.push(buffer)) {
      handleStdoutLine(line);
    }
  });

  stderr.on('data', (chunk: Buffer | string) => {
    if (pythonOcr !== proc) {
      return;
    }

    const buffer = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
    for (const line of stderrFramer.push(buffer)) {
      handleStderrLine(line);
    }
  });

  proc.on('error', (error) => {
    handleProcessFailure(
      proc,
      `Python OCR process error: ${error}`,
      `Python OCR process failed before completing the protocol handshake: ${error}; ${OCR_PROTOCOL_REBUILD_HINT}`
    );
  });

  proc.on('exit', (code, signal) => {
    handleProcessFailure(
      proc,
      `Python OCR process exited unexpectedly (code: ${code}, signal: ${signal})`,
      `Python OCR process exited before completing the protocol handshake (code: ${code}, signal: ${signal}); ${OCR_PROTOCOL_REBUILD_HINT}`
    );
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

  if (!handshakeSettled) {
    settleHandshake('Python OCR service is shutting down.');
  }
  rejectActiveRequest(new Error('Python OCR service is shutting down.'));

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
  const stdin = stdinStream;
  stdinStream = null;
  stdin?.end();
  proc.stdout?.destroy();
  proc.stderr?.destroy();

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

async function executeOcr(imageBuffer: Buffer): Promise<OcrResult> {
  // Warm-up is deferred until after the window is shown. Requests made in the
  // meantime wait for the process instead of failing.
  const restart = ensureOcrRunning();

  if (restart) {
    await restart;
  }

  await waitForOcrInitialization();
  await waitForOcrHandshake();

  // 1. Ensure the persistent process is running
  if (!pythonOcr || pythonOcr.killed || !stdinStream) {
    throw new Error('Python OCR service is not initialized or is closed.');
  }

  // A request resets the idle countdown. The timer stays canceled until the
  // last in-flight request settles.
  inFlightOcrRequests += 1;
  scheduleIdleShutdown();

  return new Promise((resolve, reject) => {
    const requestId = (requestSequence += 1);
    let tempFilePath: string | null = null;
    let settled = false;
    let timeout: NodeJS.Timeout | null = null;

    /**
     * Single settle path: clears the timer, removes the active request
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

      if (activeRequest?.id === requestId) {
        activeRequest = null;
      }

      if (tempFilePath) {
        deleteTempImage(tempFilePath);
      }

      inFlightOcrRequests = Math.max(0, inFlightOcrRequests - 1);
      settle();

      // The process is idle again once the last request settles, so restart
      // the countdown from this point.
      scheduleIdleShutdown();
    }

    activeRequest = {
      id: requestId,
      resolve: (result) => finish(() => resolve(result)),
      reject: (error) => finish(() => reject(error)),
    };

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

      tempFilePath = path.join(appDataDir, `ocr-image_${uuidv4()}.png`);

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

async function runOcr(imageBuffer: Buffer): Promise<OcrResult> {
  // Requests are serialized so a single response always belongs to the one
  // in-flight request instead of racing with a second request's listener.
  const result = requestQueue.then(() => executeOcr(imageBuffer));
  requestQueue = result.then(
    () => undefined,
    () => undefined
  );
  return result;
}

export {
  initPythonOcr,
  cleanUpPythonOcr,
  getOcrStatus,
  onOcrStatusChange,
  runOcr,
};
