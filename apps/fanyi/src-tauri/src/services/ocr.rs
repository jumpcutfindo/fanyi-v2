//! Python OCR sidecar supervisor over newline-delimited stdio JSON.
//!
//! Commands are written to the sidecar's stdin; results are read from stdout
//! lines prefixed with `@fanyi:` and logs are JSON lines on stderr. The
//! supervisor keeps Electron's lifecycle semantics: deferred warm-up, lazy
//! restart, 15-minute idle shutdown, 30-second request timeout, serialized
//! requests, and a 3-second graceful shutdown before killing the process tree.
//! Dictionary translations are ported in S2-7/S2-8 and are intentionally empty
//! for now.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_shell::process::{CommandChild, CommandEvent};
use tauri_plugin_shell::ShellExt;
use tokio::sync::{mpsc, oneshot, watch, Mutex as AsyncMutex};
use uuid::Uuid;

use crate::paths;

pub const OCR_STATUS_EVENT: &str = "ocr-status-changed";

const OCR_PROTOCOL_VERSION: u64 = 2;
const OCR_LINE_PREFIX: &str = "@fanyi:";
const OCR_REBUILD_HINT: &str = "rebuild the OCR sidecar with `pnpm --filter python-ocr build`";
const OCR_MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
const OCR_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(120);
const OCR_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const OCR_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
const OCR_IDLE_SHUTDOWN: Duration = Duration::from_secs(15 * 60);
pub const OCR_WARMUP_DELAY: Duration = Duration::from_secs(2);

/// Renderer-facing OCR status contract (`OcrStatus` in shared types).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OcrStatus {
    Startup,
    Available,
    Unavailable,
    Shutdown,
}

/// One recognized text box from Python.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct OcrResultItem {
    pub coordinates: Vec<Vec<i64>>,
    pub text: String,
    pub confidence: f64,
}

/// OCR output payload shared with the renderer.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct OcrResult {
    pub results: Vec<OcrResultItem>,
    pub segmented_text: Vec<String>,
}

/// OCR response returned to the renderer.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrResponse {
    pub ocr_result: OcrResult,
    /// Dictionary lookup is ported in S2-7/S2-8; never faked with placeholders.
    pub translations: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq)]
enum ProtocolMessage {
    ModelReady { protocol: Option<u64> },
    OcrResult(OcrResult),
    Error(String),
}

#[derive(Debug, PartialEq)]
enum ProtocolLine {
    Noise,
    Invalid(String),
    Message(ProtocolMessage),
}

#[derive(Debug, Clone)]
struct ProcessSpec {
    program: PathBuf,
    env: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
struct OcrConfig {
    program: PathBuf,
    env: Vec<(String, String)>,
    image_dir: PathBuf,
}

impl OcrConfig {
    fn from_app(app: &AppHandle) -> Result<Self, String> {
        let resource_dir = app
            .path()
            .resource_dir()
            .map_err(|error| format!("failed to resolve the resource directory: {error}"))?;
        let temp_dir = app
            .path()
            .temp_dir()
            .map_err(|error| format!("failed to resolve the temp directory: {error}"))?;
        let user_data_path = paths::app_data_dir(app)?;
        let executable_name = format!("fanyi_ocr{}", std::env::consts::EXE_SUFFIX);

        let (program, public_path) = if tauri::is_dev() {
            // Dev smoke uses the PyInstaller build in apps/python-ocr/dist. S2-9
            // adds the packaged externalBin resource path.
            let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            let apps_dir = manifest_dir.join("..").join("..");
            (
                apps_dir
                    .join("python-ocr")
                    .join("dist")
                    .join(&executable_name),
                manifest_dir.join("..").join("public"),
            )
        } else {
            (resource_dir.clone(), resource_dir)
        };

        let public_path = public_path.to_string_lossy().into_owned();
        let env = vec![
            ("OCR_PUBLIC_PATH".to_string(), public_path.clone()),
            ("PUBLIC_PATH".to_string(), public_path),
            (
                "USER_DATA_PATH".to_string(),
                user_data_path.to_string_lossy().into_owned(),
            ),
            (
                "PADDLE_PDX_DISABLE_MODEL_SOURCE_CHECK".to_string(),
                "1".to_string(),
            ),
        ];

        Ok(Self {
            program,
            env,
            image_dir: temp_dir.join("fanyi"),
        })
    }

    fn process_spec(&self) -> ProcessSpec {
        ProcessSpec {
            program: self.program.clone(),
            env: self.env.clone(),
        }
    }
}

#[derive(Debug)]
enum BackendEvent {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    Error(String),
    Exited { code: Option<i32> },
}

type EventSender = mpsc::UnboundedSender<BackendEvent>;

trait OcrBackend: Send + Sync {
    fn write_line(&self, line: &str) -> Result<(), String>;
    fn kill(&self);
}

trait BackendFactory: Send + Sync {
    fn spawn(&self, spec: &ProcessSpec, events: EventSender)
        -> Result<Box<dyn OcrBackend>, String>;
}

trait StatusEmitter: Send + Sync {
    fn emit(&self, status: OcrStatus);
}

struct TauriStatusEmitter {
    app: AppHandle,
}

impl StatusEmitter for TauriStatusEmitter {
    fn emit(&self, status: OcrStatus) {
        if let Err(error) = self.app.emit(OCR_STATUS_EVENT, status) {
            eprintln!("[OCR] failed to emit {OCR_STATUS_EVENT}: {error}");
        }
    }
}

struct ShellBackend {
    child: Mutex<Option<CommandChild>>,
}

impl OcrBackend for ShellBackend {
    fn write_line(&self, line: &str) -> Result<(), String> {
        let mut guard = self.child.lock().expect("OCR child process lock poisoned");
        let child = guard
            .as_mut()
            .ok_or_else(|| "OCR sidecar is not running".to_string())?;
        let mut bytes = Vec::with_capacity(line.len() + 1);
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
        child
            .write(&bytes)
            .map_err(|error| format!("failed to write to OCR sidecar: {error}"))
    }

    fn kill(&self) {
        let child = self
            .child
            .lock()
            .expect("OCR child process lock poisoned")
            .take();
        if let Some(child) = child {
            if let Err(error) = child.kill() {
                eprintln!("[OCR] failed to kill OCR process tree: {error}");
            }
        }
    }
}

struct ShellBackendFactory {
    app: AppHandle,
}

impl BackendFactory for ShellBackendFactory {
    fn spawn(
        &self,
        spec: &ProcessSpec,
        events: EventSender,
    ) -> Result<Box<dyn OcrBackend>, String> {
        let mut command = self
            .app
            .shell()
            .command(&spec.program)
            .set_raw_out(true)
            .set_process_group(true)
            .kill_on_drop(true);
        for (key, value) in &spec.env {
            command = command.env(key, value);
        }

        let (mut rx, child) = command.spawn().map_err(|error| {
            format!(
                "failed to spawn OCR sidecar {}: {error}",
                spec.program.display()
            )
        })?;

        tauri::async_runtime::spawn(async move {
            while let Some(event) = rx.recv().await {
                let mapped = match event {
                    CommandEvent::Stdout(bytes) => BackendEvent::Stdout(bytes),
                    CommandEvent::Stderr(bytes) => BackendEvent::Stderr(bytes),
                    CommandEvent::Error(message) => BackendEvent::Error(message),
                    CommandEvent::Terminated(payload) => {
                        BackendEvent::Exited { code: payload.code }
                    }
                    _ => continue,
                };
                if events.send(mapped).is_err() {
                    break;
                }
            }
        });

        Ok(Box::new(ShellBackend {
            child: Mutex::new(Some(child)),
        }))
    }
}

/// Splits raw stdout/stderr chunks into bounded lines and drops oversized ones.
#[derive(Debug)]
struct LineFramer {
    buffer: Vec<u8>,
    discarding: bool,
    max_bytes: usize,
}

impl LineFramer {
    fn new(max_bytes: usize) -> Self {
        Self {
            buffer: Vec::new(),
            discarding: false,
            max_bytes,
        }
    }

    fn push(&mut self, chunk: &[u8]) -> Vec<Vec<u8>> {
        let mut lines = Vec::new();

        for &byte in chunk {
            if byte == b'\n' {
                if self.discarding {
                    self.buffer.clear();
                    self.discarding = false;
                } else {
                    let mut line = std::mem::take(&mut self.buffer);
                    if line.last() == Some(&b'\r') {
                        line.pop();
                    }
                    lines.push(line);
                }
            } else if self.discarding {
                continue;
            } else if self.buffer.len() >= self.max_bytes {
                self.buffer.clear();
                self.discarding = true;
            } else {
                self.buffer.push(byte);
            }
        }

        lines
    }
}

#[derive(Debug, Deserialize)]
struct StderrLogPayload {
    #[serde(rename = "type")]
    level: String,
    message: String,
}

fn format_stderr_line(line: &[u8]) -> String {
    let text = String::from_utf8_lossy(line);
    let trimmed = text.trim();

    match serde_json::from_str::<StderrLogPayload>(trimmed) {
        Ok(payload) => format!("[OCR] {}: {}", payload.level, payload.message),
        Err(_) => format!("[OCR] {trimmed}"),
    }
}

fn unsupported_protocol_message(reported: Option<u64>) -> Option<String> {
    match reported {
        Some(OCR_PROTOCOL_VERSION) => None,
        Some(version) => Some(format!(
            "unsupported OCR sidecar protocol version {version} (expected {OCR_PROTOCOL_VERSION}); {OCR_REBUILD_HINT}"
        )),
        None => Some(format!(
            "OCR sidecar did not report a protocol version; {OCR_REBUILD_HINT}"
        )),
    }
}

fn parse_protocol_line(line: &[u8]) -> ProtocolLine {
    let text = String::from_utf8_lossy(line);
    let Some(json) = text.strip_prefix(OCR_LINE_PREFIX) else {
        return ProtocolLine::Noise;
    };

    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return ProtocolLine::Invalid("line is not valid JSON".to_string());
    };
    let Some(action) = value.get("action").and_then(serde_json::Value::as_str) else {
        return ProtocolLine::Invalid("payload is missing `action`".to_string());
    };

    match action {
        "model_ready" => ProtocolLine::Message(ProtocolMessage::ModelReady {
            protocol: value.get("protocol").and_then(serde_json::Value::as_u64),
        }),
        "ocr_result" => {
            let Some(data) = value.get("data") else {
                return ProtocolLine::Invalid("ocr_result payload is missing `data`".to_string());
            };
            match serde_json::from_value::<OcrResult>(data.clone()) {
                Ok(result) => ProtocolLine::Message(ProtocolMessage::OcrResult(result)),
                Err(error) => ProtocolLine::Invalid(format!("invalid ocr_result payload: {error}")),
            }
        }
        "error" => match value.get("message").and_then(serde_json::Value::as_str) {
            Some(message) => ProtocolLine::Message(ProtocolMessage::Error(message.to_string())),
            None => ProtocolLine::Invalid("error payload is missing `message`".to_string()),
        },
        other => ProtocolLine::Invalid(format!("unknown OCR action `{other}`")),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum HandshakeState {
    Pending,
    Ready,
    Failed(String),
}

struct PendingRequest {
    id: u64,
    generation: u64,
    reply: oneshot::Sender<Result<OcrResult, String>>,
}

struct ProcessEntry {
    generation: u64,
    backend: Box<dyn OcrBackend>,
    stdout_framer: LineFramer,
    stderr_framer: LineFramer,
    handshake_complete: bool,
}

struct SupervisorState {
    status: OcrStatus,
    generation: u64,
    process: Option<ProcessEntry>,
    handshake_tx: watch::Sender<HandshakeState>,
    pending_request: Option<PendingRequest>,
    next_request_id: u64,
    in_flight: usize,
    idle_generation: u64,
}

struct Inner {
    state: Mutex<SupervisorState>,
    lifecycle: AsyncMutex<()>,
    requests: AsyncMutex<()>,
    config: OcrConfig,
    factory: Box<dyn BackendFactory>,
    emitter: Box<dyn StatusEmitter>,
    exit_tx: watch::Sender<Option<u64>>,
    exiting: AtomicBool,
}

/// Shared supervisor for the Python OCR sidecar.
#[derive(Clone)]
pub struct OcrService {
    inner: Arc<Inner>,
}

impl OcrService {
    pub fn new(app: AppHandle) -> Result<Self, String> {
        let config = OcrConfig::from_app(&app)?;
        let factory = Box::new(ShellBackendFactory { app: app.clone() });
        let emitter = Box::new(TauriStatusEmitter { app });
        Ok(Self::with_parts(config, factory, emitter))
    }

    fn with_parts(
        config: OcrConfig,
        factory: Box<dyn BackendFactory>,
        emitter: Box<dyn StatusEmitter>,
    ) -> Self {
        let (handshake_tx, _) = watch::channel(HandshakeState::Failed(
            "OCR service has not started".to_string(),
        ));
        let (exit_tx, _) = watch::channel(None);

        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(SupervisorState {
                    status: OcrStatus::Startup,
                    generation: 0,
                    process: None,
                    handshake_tx,
                    pending_request: None,
                    next_request_id: 0,
                    in_flight: 0,
                    idle_generation: 0,
                }),
                lifecycle: AsyncMutex::new(()),
                requests: AsyncMutex::new(()),
                config,
                factory,
                emitter,
                exit_tx,
                exiting: AtomicBool::new(false),
            }),
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, SupervisorState> {
        self.inner.state.lock().expect("OCR state lock poisoned")
    }

    fn emit_status(&self, status: OcrStatus) {
        self.inner.emitter.emit(status);
    }

    pub fn status(&self) -> OcrStatus {
        self.lock_state().status
    }

    pub async fn start(&self) -> Result<(), String> {
        let _lifecycle = self.inner.lifecycle.lock().await;
        self.start_locked()
    }

    fn start_locked(&self) -> Result<(), String> {
        if self.inner.exiting.load(Ordering::Acquire) {
            return Err("OCR service is shutting down".to_string());
        }
        {
            let state = self.lock_state();
            if state.process.is_some()
                && matches!(state.status, OcrStatus::Startup | OcrStatus::Available)
            {
                return Ok(());
            }
        }

        let old_process = self.lock_state().process.take();
        if let Some(entry) = old_process {
            entry.backend.kill();
        }

        let generation = {
            let mut state = self.lock_state();
            state.generation = state.generation.wrapping_add(1);
            state.generation
        };
        let (event_tx, mut event_rx) = mpsc::unbounded_channel();

        match self
            .inner
            .factory
            .spawn(&self.inner.config.process_spec(), event_tx)
        {
            Ok(backend) => {
                let (handshake_tx, _) = watch::channel(HandshakeState::Pending);
                let emit_startup = {
                    let mut state = self.lock_state();
                    state.process = Some(ProcessEntry {
                        generation,
                        backend,
                        stdout_framer: LineFramer::new(OCR_MAX_LINE_BYTES),
                        stderr_framer: LineFramer::new(OCR_MAX_LINE_BYTES),
                        handshake_complete: false,
                    });
                    state.handshake_tx = handshake_tx;
                    state.idle_generation = state.idle_generation.wrapping_add(1);
                    let changed = state.status != OcrStatus::Startup;
                    state.status = OcrStatus::Startup;
                    changed
                };

                let service = self.clone();
                tokio::spawn(async move {
                    while let Some(event) = event_rx.recv().await {
                        service.handle_backend_event(generation, event);
                    }
                });

                if emit_startup {
                    self.emit_status(OcrStatus::Startup);
                }
                Ok(())
            }
            Err(error) => {
                let message = format!("failed to start OCR sidecar: {error}");
                let emit_unavailable = {
                    let mut state = self.lock_state();
                    state.idle_generation = state.idle_generation.wrapping_add(1);
                    state
                        .handshake_tx
                        .send_replace(HandshakeState::Failed(message.clone()));
                    let changed = state.status != OcrStatus::Unavailable;
                    state.status = OcrStatus::Unavailable;
                    changed
                };
                eprintln!("[OCR] {message}");
                if emit_unavailable {
                    self.emit_status(OcrStatus::Unavailable);
                }
                Err(message)
            }
        }
    }

    /// Stops the sidecar, waiting up to 3 seconds before killing the process tree.
    #[cfg(test)]
    pub async fn shutdown(&self) {
        let _lifecycle = self.inner.lifecycle.lock().await;
        self.shutdown_locked().await;
    }

    /// Final app-exit shutdown; prevents a late warm-up or request from spawning a new sidecar.
    pub async fn shutdown_for_exit(&self) {
        self.inner.exiting.store(true, Ordering::Release);
        let _lifecycle = self.inner.lifecycle.lock().await;
        self.shutdown_locked().await;
    }

    async fn shutdown_locked(&self) {
        let mut exit_rx = self.inner.exit_tx.subscribe();
        let (emit_shutdown, pending, generation) = {
            let mut state = self.lock_state();
            state.idle_generation = state.idle_generation.wrapping_add(1);
            let changed = state.status != OcrStatus::Shutdown;
            state.status = OcrStatus::Shutdown;

            if matches!(*state.handshake_tx.borrow(), HandshakeState::Pending) {
                state.handshake_tx.send_replace(HandshakeState::Failed(
                    "OCR service is shutting down".to_string(),
                ));
            }

            let pending = state.pending_request.take();
            let generation = state.process.as_ref().map(|entry| entry.generation);
            if let Some(entry) = state.process.as_ref() {
                if let Err(error) = entry.backend.write_line(r#"{"action":"exit"}"#) {
                    eprintln!("[OCR] failed to send exit command to sidecar: {error}");
                }
            }

            (changed, pending, generation)
        };

        if let Some(pending) = pending {
            let _ = pending
                .reply
                .send(Err("OCR service is shutting down".to_string()));
        }
        if emit_shutdown {
            self.emit_status(OcrStatus::Shutdown);
        }

        let Some(generation) = generation else {
            return;
        };

        let exited_gracefully = tokio::time::timeout(OCR_SHUTDOWN_TIMEOUT, async {
            loop {
                if *exit_rx.borrow_and_update() == Some(generation) {
                    return;
                }
                if exit_rx.changed().await.is_err() {
                    return;
                }
            }
        })
        .await
        .is_ok();

        if !exited_gracefully {
            let process = {
                let mut state = self.lock_state();
                if state
                    .process
                    .as_ref()
                    .is_some_and(|entry| entry.generation == generation)
                {
                    state.process.take()
                } else {
                    None
                }
            };
            if let Some(entry) = process {
                eprintln!("[OCR] sidecar did not exit gracefully, killing process tree");
                entry.backend.kill();
            }
        }
    }

    fn arm_idle_locked(state: &mut SupervisorState) -> Option<u64> {
        state.idle_generation = state.idle_generation.wrapping_add(1);
        let ready = state.status == OcrStatus::Available
            && state.in_flight == 0
            && state
                .process
                .as_ref()
                .is_some_and(|entry| entry.handshake_complete);
        ready.then_some(state.idle_generation)
    }

    fn spawn_idle_timer(&self, generation: u64) {
        let service = self.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                tokio::time::sleep(OCR_IDLE_SHUTDOWN).await;
                service.shutdown_if_idle(generation).await;
            });
        }
    }

    async fn shutdown_if_idle(&self, idle_generation: u64) {
        let _lifecycle = self.inner.lifecycle.lock().await;
        {
            let state = self.lock_state();
            if state.idle_generation != idle_generation
                || state.status != OcrStatus::Available
                || state.in_flight != 0
                || !state
                    .process
                    .as_ref()
                    .is_some_and(|entry| entry.handshake_complete)
            {
                return;
            }
        }
        self.shutdown_locked().await;
    }

    fn handle_backend_event(&self, generation: u64, event: BackendEvent) {
        match event {
            BackendEvent::Stdout(chunk) => {
                let lines = {
                    let mut state = self.lock_state();
                    let Some(entry) = state.process.as_mut() else {
                        return;
                    };
                    if entry.generation != generation {
                        return;
                    }
                    entry.stdout_framer.push(&chunk)
                };
                for line in lines {
                    self.handle_stdout_line(generation, &line);
                }
            }
            BackendEvent::Stderr(chunk) => {
                let lines = {
                    let mut state = self.lock_state();
                    let Some(entry) = state.process.as_mut() else {
                        return;
                    };
                    if entry.generation != generation {
                        return;
                    }
                    entry.stderr_framer.push(&chunk)
                };
                for line in lines {
                    if line.iter().all(|byte| byte.is_ascii_whitespace()) {
                        continue;
                    }
                    eprintln!("{}", format_stderr_line(&line));
                }
            }
            BackendEvent::Error(message) => {
                self.handle_process_failure(generation, format!("OCR sidecar error: {message}"));
            }
            BackendEvent::Exited { code } => self.handle_process_exit(generation, code),
        }
    }

    fn handle_stdout_line(&self, generation: u64, line: &[u8]) {
        match parse_protocol_line(line) {
            ProtocolLine::Noise => {}
            ProtocolLine::Invalid(reason) => {
                eprintln!("[OCR] failed to parse stdout protocol line: {reason}");
            }
            ProtocolLine::Message(ProtocolMessage::ModelReady { protocol }) => {
                self.handle_model_ready(generation, protocol);
            }
            ProtocolLine::Message(ProtocolMessage::OcrResult(result)) => {
                self.deliver_result(generation, Ok(result));
            }
            ProtocolLine::Message(ProtocolMessage::Error(message)) => {
                eprintln!("[OCR] error: {message}");
                self.deliver_result(generation, Err(message));
            }
        }
    }

    fn handle_model_ready(&self, generation: u64, protocol: Option<u64>) {
        if let Some(message) = unsupported_protocol_message(protocol) {
            self.fail_handshake(generation, message);
            return;
        }

        let (emit_available, idle_generation) = {
            let mut state = self.lock_state();
            if state.status == OcrStatus::Shutdown {
                return;
            }
            let Some(entry) = state.process.as_mut() else {
                return;
            };
            if entry.generation != generation || entry.handshake_complete {
                return;
            }
            entry.handshake_complete = true;

            state.handshake_tx.send_replace(HandshakeState::Ready);
            let changed = state.status != OcrStatus::Available;
            state.status = OcrStatus::Available;
            let idle_generation = Self::arm_idle_locked(&mut state);
            (changed, idle_generation)
        };

        if emit_available {
            self.emit_status(OcrStatus::Available);
        }
        if let Some(idle_generation) = idle_generation {
            self.spawn_idle_timer(idle_generation);
        }
    }

    fn fail_handshake(&self, generation: u64, message: String) {
        let (emit_unavailable, process, pending) = {
            let mut state = self.lock_state();
            let Some(entry) = state.process.as_ref() else {
                return;
            };
            if entry.generation != generation
                || matches!(*state.handshake_tx.borrow(), HandshakeState::Ready)
            {
                return;
            }

            state
                .handshake_tx
                .send_replace(HandshakeState::Failed(message.clone()));
            state.idle_generation = state.idle_generation.wrapping_add(1);
            let process = state.process.take();
            let pending = state.pending_request.take();
            let changed = state.status != OcrStatus::Unavailable;
            state.status = OcrStatus::Unavailable;
            (changed, process, pending)
        };

        eprintln!("[OCR] {message}");
        if let Some(pending) = pending {
            let _ = pending.reply.send(Err(message));
        }
        if let Some(entry) = process {
            entry.backend.kill();
        }
        if emit_unavailable {
            self.emit_status(OcrStatus::Unavailable);
        }
    }

    fn deliver_result(&self, generation: u64, result: Result<OcrResult, String>) {
        let pending = {
            let mut state = self.lock_state();
            let process_matches = state
                .process
                .as_ref()
                .is_some_and(|entry| entry.generation == generation);
            if !process_matches {
                return;
            }
            match state.pending_request.as_ref() {
                Some(pending) if pending.generation == generation => state.pending_request.take(),
                _ => None,
            }
        };

        match pending {
            Some(pending) => {
                let _ = pending.reply.send(result);
            }
            None if result.is_ok() => {
                eprintln!("[OCR] received OCR result with no active request");
            }
            None => {}
        }
    }

    fn handle_process_failure(&self, generation: u64, message: String) {
        let (emit_unavailable, handshake_failure, pending, process) = {
            let mut state = self.lock_state();
            if state.status == OcrStatus::Shutdown {
                return;
            }
            let Some(entry) = state.process.as_ref() else {
                return;
            };
            if entry.generation != generation {
                return;
            }
            let process = state.process.take();
            let Some(entry) = process.as_ref() else {
                return;
            };
            let handshake_pending = !entry.handshake_complete;
            let failure = if handshake_pending {
                format!("{message} before completing the protocol handshake; {OCR_REBUILD_HINT}")
            } else {
                message
            };

            if handshake_pending {
                state
                    .handshake_tx
                    .send_replace(HandshakeState::Failed(failure.clone()));
            }
            state.idle_generation = state.idle_generation.wrapping_add(1);
            let pending = state.pending_request.take();
            let changed = state.status != OcrStatus::Unavailable;
            state.status = OcrStatus::Unavailable;
            (changed, failure, pending, process)
        };

        eprintln!("[OCR] {handshake_failure}");
        if let Some(pending) = pending {
            let _ = pending.reply.send(Err(handshake_failure));
        }
        if let Some(entry) = process {
            entry.backend.kill();
        }
        if emit_unavailable {
            self.emit_status(OcrStatus::Unavailable);
        }
    }

    fn handle_process_exit(&self, generation: u64, code: Option<i32>) {
        let (emit_unavailable, pending, message) = {
            let mut state = self.lock_state();
            let matches_process = state
                .process
                .as_ref()
                .is_some_and(|entry| entry.generation == generation);
            if !matches_process {
                return;
            }
            let entry = state.process.take().expect("checked process exists");
            state.idle_generation = state.idle_generation.wrapping_add(1);

            if state.status == OcrStatus::Shutdown {
                let pending = state.pending_request.take();
                let message = pending
                    .as_ref()
                    .map(|_| "OCR service is shutting down".to_string());
                (false, pending, message)
            } else {
                let message = if entry.handshake_complete {
                    format!("OCR sidecar exited unexpectedly (code: {code:?})")
                } else {
                    format!(
                        "OCR sidecar exited before completing the protocol handshake (code: {code:?}); {OCR_REBUILD_HINT}"
                    )
                };

                if !entry.handshake_complete {
                    state
                        .handshake_tx
                        .send_replace(HandshakeState::Failed(message.clone()));
                }
                let pending = state.pending_request.take();
                let changed = state.status != OcrStatus::Unavailable;
                state.status = OcrStatus::Unavailable;
                (changed, pending, Some(message))
            }
        };

        self.inner.exit_tx.send_replace(Some(generation));

        if let Some(message) = message {
            eprintln!("[OCR] {message}");
            if let Some(pending) = pending {
                let _ = pending.reply.send(Err(message));
            }
        }
        if emit_unavailable {
            self.emit_status(OcrStatus::Unavailable);
        }
    }

    async fn ensure_process_started(&self) -> Result<(), String> {
        let _lifecycle = self.inner.lifecycle.lock().await;
        self.start_locked()
    }

    async fn wait_for_handshake(
        &self,
        generation: u64,
        mut handshake_rx: watch::Receiver<HandshakeState>,
    ) -> Result<(), String> {
        let wait = async {
            loop {
                match handshake_rx.borrow_and_update().clone() {
                    HandshakeState::Ready => return Ok(()),
                    HandshakeState::Failed(message) => return Err(message),
                    HandshakeState::Pending => {}
                }
                if handshake_rx.changed().await.is_err() {
                    return Err("OCR sidecar handshake channel closed".to_string());
                }
            }
        };

        match tokio::time::timeout(OCR_HANDSHAKE_TIMEOUT, wait).await {
            Ok(result) => result,
            Err(_) => {
                let message = format!(
                    "OCR sidecar did not report a supported protocol within {} ms; {OCR_REBUILD_HINT}",
                    OCR_HANDSHAKE_TIMEOUT.as_millis()
                );
                self.fail_handshake(generation, message.clone());
                Err(message)
            }
        }
    }

    /// Runs OCR on raw PNG bytes and returns the recognized text.
    pub async fn recognize(&self, image_bytes: Vec<u8>) -> Result<OcrResult, String> {
        let _request = self.inner.requests.lock().await;
        let request_id = {
            let mut state = self.lock_state();
            state.in_flight += 1;
            state.idle_generation = state.idle_generation.wrapping_add(1);
            state.next_request_id = state.next_request_id.wrapping_add(1);
            state.next_request_id
        };
        let mut cleanup = RequestCleanup {
            service: self.clone(),
            request_id,
            temp_path: None,
        };

        self.run_request(request_id, image_bytes, &mut cleanup)
            .await
    }

    async fn run_request(
        &self,
        request_id: u64,
        image_bytes: Vec<u8>,
        cleanup: &mut RequestCleanup,
    ) -> Result<OcrResult, String> {
        self.ensure_process_started().await?;

        let (generation, handshake_rx) = {
            let state = self.lock_state();
            (state.generation, state.handshake_tx.subscribe())
        };
        self.wait_for_handshake(generation, handshake_rx).await?;

        let image_dir = self.inner.config.image_dir.clone();
        let image_path =
            tokio::task::spawn_blocking(move || write_temp_image(&image_dir, &image_bytes))
                .await
                .map_err(|error| format!("OCR temp image task failed: {error}"))??;
        cleanup.temp_path = Some(image_path.clone());

        let command = serde_json::json!({
            "action": "run_ocr",
            "image_path": image_path.to_string_lossy(),
        })
        .to_string();

        let (reply_rx, write_result) = {
            let mut state = self.lock_state();
            let ready = state
                .process
                .as_ref()
                .is_some_and(|entry| entry.generation == generation && entry.handshake_complete);
            if !ready {
                return Err("Python OCR service is not initialized or is closed.".to_string());
            }
            let (reply_tx, reply_rx) = oneshot::channel();
            state.pending_request = Some(PendingRequest {
                id: request_id,
                generation,
                reply: reply_tx,
            });
            let result = state
                .process
                .as_ref()
                .expect("process was checked above")
                .backend
                .write_line(&command);
            if result.is_err() {
                state.pending_request = None;
            }
            (reply_rx, result)
        };

        if let Err(error) = write_result {
            return Err(format!("Failed to write to Python process: {error}"));
        }

        match tokio::time::timeout(OCR_REQUEST_TIMEOUT, reply_rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("OCR sidecar did not send a response".to_string()),
            Err(_) => Err(format!(
                "OCR request timed out after {} ms",
                OCR_REQUEST_TIMEOUT.as_millis()
            )),
        }
    }

    fn finish_request(&self, request_id: u64) {
        let idle_generation = {
            let mut state = self.lock_state();
            if state
                .pending_request
                .as_ref()
                .is_some_and(|pending| pending.id == request_id)
            {
                state.pending_request = None;
            }
            state.in_flight = state.in_flight.saturating_sub(1);
            Self::arm_idle_locked(&mut state)
        };

        if let Some(idle_generation) = idle_generation {
            self.spawn_idle_timer(idle_generation);
        }
    }
}

struct RequestCleanup {
    service: OcrService,
    request_id: u64,
    temp_path: Option<PathBuf>,
}

impl Drop for RequestCleanup {
    fn drop(&mut self) {
        if let Some(path) = self.temp_path.take() {
            remove_temp_image(&path);
        }
        self.service.finish_request(self.request_id);
    }
}

fn write_temp_image(image_dir: &Path, image_bytes: &[u8]) -> Result<PathBuf, String> {
    fs::create_dir_all(image_dir).map_err(|error| {
        format!(
            "failed to create OCR temp directory {}: {error}",
            image_dir.display()
        )
    })?;
    let path = image_dir.join(format!("ocr-image-{}.png", Uuid::new_v4()));
    if let Err(error) = fs::write(&path, image_bytes) {
        let _ = fs::remove_file(&path);
        return Err(format!(
            "failed to write OCR temp image {}: {error}",
            path.display()
        ));
    }
    Ok(path)
}

fn remove_temp_image(path: &Path) {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            eprintln!(
                "[OCR] failed to delete temp image {}: {error}",
                path.display()
            );
        }
    }
}

/// Runs OCR on a raw PNG request body and returns the result with staging
/// translations left empty until the dictionary port lands.
#[tauri::command]
pub async fn perform_ocr_with_screenshot(
    ocr: State<'_, OcrService>,
    request: Request<'_>,
) -> Result<OcrResponse, String> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("perform_ocr_with_screenshot expects a raw PNG request body".to_string());
    };
    let image_bytes = bytes.clone();
    let ocr_result = ocr.recognize(image_bytes).await?;
    Ok(OcrResponse {
        ocr_result,
        translations: Vec::new(),
    })
}

#[tauri::command]
pub fn get_ocr_status(ocr: State<'_, OcrService>) -> OcrStatus {
    ocr.status()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use tokio::task::JoinHandle;

    use super::{
        format_stderr_line, parse_protocol_line, unsupported_protocol_message, BackendEvent,
        BackendFactory, EventSender, LineFramer, OcrBackend, OcrConfig, OcrResult, OcrResultItem,
        OcrService, OcrStatus, ProcessSpec, ProtocolLine, ProtocolMessage, StatusEmitter,
        OCR_IDLE_SHUTDOWN, OCR_MAX_LINE_BYTES, OCR_REBUILD_HINT, OCR_REQUEST_TIMEOUT,
        OCR_SHUTDOWN_TIMEOUT,
    };

    #[derive(Clone, Default)]
    struct RecordingEmitter {
        statuses: Arc<Mutex<Vec<OcrStatus>>>,
    }

    impl RecordingEmitter {
        fn statuses(&self) -> Vec<OcrStatus> {
            self.statuses
                .lock()
                .expect("emitter statuses lock poisoned")
                .clone()
        }
    }

    impl StatusEmitter for RecordingEmitter {
        fn emit(&self, status: OcrStatus) {
            self.statuses
                .lock()
                .expect("emitter statuses lock poisoned")
                .push(status);
        }
    }

    #[derive(Default)]
    struct FakeState {
        writes: Mutex<Vec<String>>,
        sender: Mutex<Vec<EventSender>>,
        write_notify: tokio::sync::Notify,
        kill_count: AtomicUsize,
        spawn_count: AtomicUsize,
    }

    impl FakeState {
        fn writes(&self) -> Vec<String> {
            self.writes
                .lock()
                .expect("fake writes lock poisoned")
                .clone()
        }

        fn spawn_count(&self) -> usize {
            self.spawn_count.load(Ordering::SeqCst)
        }

        fn kill_count(&self) -> usize {
            self.kill_count.load(Ordering::SeqCst)
        }

        fn sender(&self, index: usize) -> EventSender {
            let senders = self.sender.lock().expect("fake sender lock poisoned");
            senders[index].clone()
        }

        fn emit_stdout(&self, index: usize, line: &str) {
            self.sender(index)
                .send(BackendEvent::Stdout(line.as_bytes().to_vec()))
                .expect("fake stdout event should send");
        }

        fn emit_ready(&self, index: usize) {
            self.emit_stdout(
                index,
                "@fanyi:{\"action\":\"model_ready\",\"protocol\":2}\n",
            );
        }

        fn emit_result(&self, index: usize) {
            let line = serde_json::json!({
                "action": "ocr_result",
                "data": sample_result(),
            });
            self.emit_stdout(index, &format!("@fanyi:{line}\n"));
        }

        fn emit_error(&self, index: usize, message: &str) {
            let line = serde_json::json!({"action": "error", "message": message});
            self.emit_stdout(index, &format!("@fanyi:{line}\n"));
        }

        fn emit_exited(&self, index: usize, code: Option<i32>) {
            self.sender(index)
                .send(BackendEvent::Exited { code })
                .expect("fake exit event should send");
        }

        fn image_path(&self, index: usize) -> PathBuf {
            let writes = self.writes();
            let command: serde_json::Value =
                serde_json::from_str(&writes[index]).expect("command should be JSON");
            PathBuf::from(
                command["image_path"]
                    .as_str()
                    .expect("run_ocr command should include image_path"),
            )
        }
    }

    struct FakeFactory {
        state: Arc<FakeState>,
    }

    struct FakeBackend {
        state: Arc<FakeState>,
    }

    impl BackendFactory for FakeFactory {
        fn spawn(
            &self,
            spec: &ProcessSpec,
            events: EventSender,
        ) -> Result<Box<dyn OcrBackend>, String> {
            assert_eq!(spec.program, PathBuf::from("fake-ocr"));
            self.state
                .sender
                .lock()
                .expect("fake sender lock poisoned")
                .push(events);
            self.state.spawn_count.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(FakeBackend {
                state: self.state.clone(),
            }))
        }
    }

    impl OcrBackend for FakeBackend {
        fn write_line(&self, line: &str) -> Result<(), String> {
            self.state
                .writes
                .lock()
                .expect("fake writes lock poisoned")
                .push(line.to_string());
            self.state.write_notify.notify_one();
            Ok(())
        }

        fn kill(&self) {
            self.state.kill_count.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct TempDirectory {
        path: PathBuf,
    }

    impl TempDirectory {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("fanyi-ocr-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path).expect("test temp directory should be created");
            Self { path }
        }

        fn image_dir(&self) -> PathBuf {
            self.path.join("fanyi")
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    struct Harness {
        service: OcrService,
        fake: Arc<FakeState>,
        emitter: RecordingEmitter,
        temp: TempDirectory,
    }

    fn harness() -> Harness {
        let fake = Arc::new(FakeState::default());
        let emitter = RecordingEmitter::default();
        let temp = TempDirectory::new();
        let config = OcrConfig {
            program: PathBuf::from("fake-ocr"),
            env: Vec::new(),
            image_dir: temp.image_dir(),
        };
        let service = OcrService::with_parts(
            config,
            Box::new(FakeFactory {
                state: fake.clone(),
            }),
            Box::new(emitter.clone()),
        );
        Harness {
            service,
            fake,
            emitter,
            temp,
        }
    }

    fn sample_result() -> OcrResult {
        OcrResult {
            results: vec![OcrResultItem {
                coordinates: vec![vec![10, 20], vec![100, 20], vec![100, 50], vec![10, 50]],
                text: "你好".to_string(),
                confidence: 0.98,
            }],
            segmented_text: vec!["你好".to_string()],
        }
    }

    async fn settle() {
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
    }

    async fn wait_for_writes(fake: &FakeState, expected: usize) {
        while fake.writes().len() < expected {
            fake.write_notify.notified().await;
        }
    }

    async fn complete_handshake(fake: &FakeState, index: usize) {
        fake.emit_ready(index);
        settle().await;
    }

    async fn start_ready(service: &OcrService, fake: &FakeState) {
        service.start().await.expect("sidecar should start");
        complete_handshake(fake, 0).await;
    }

    async fn start_request(service: &OcrService) -> JoinHandle<Result<OcrResult, String>> {
        let service = service.clone();
        let handle = tokio::spawn(async move { service.recognize(vec![1, 2, 3]).await });
        settle().await;
        handle
    }

    async fn start_ready_request(
        service: &OcrService,
        fake: &FakeState,
        expected_writes: usize,
    ) -> JoinHandle<Result<OcrResult, String>> {
        let handle = start_request(service).await;
        wait_for_writes(fake, expected_writes).await;
        handle
    }

    async fn finish_idle_shutdown() {
        tokio::time::advance(OCR_IDLE_SHUTDOWN).await;
        settle().await;
        tokio::time::advance(OCR_SHUTDOWN_TIMEOUT + std::time::Duration::from_millis(1)).await;
        settle().await;
    }

    #[test]
    fn when_line_has_no_sentinel_then_parser_treats_it_as_noise() {
        assert_eq!(
            parse_protocol_line(b"native PaddleOCR banner"),
            ProtocolLine::Noise
        );
    }

    #[test]
    fn when_line_has_sentinel_model_ready_then_protocol_is_parsed() {
        let line = b"@fanyi:{\"action\":\"model_ready\",\"protocol\":2}";

        assert_eq!(
            parse_protocol_line(line),
            ProtocolLine::Message(ProtocolMessage::ModelReady { protocol: Some(2) })
        );
    }

    #[test]
    fn when_model_ready_omits_protocol_then_parser_reports_none() {
        let line = b"@fanyi:{\"action\":\"model_ready\"}";

        assert_eq!(
            parse_protocol_line(line),
            ProtocolLine::Message(ProtocolMessage::ModelReady { protocol: None })
        );
    }

    #[test]
    fn when_line_is_split_across_chunks_inside_utf8_then_framer_decodes_it() {
        let mut framer = LineFramer::new(OCR_MAX_LINE_BYTES);
        let line = "@fanyi:{\"action\":\"error\",\"message\":\"图片\"}";
        let bytes = format!("{line}\n").into_bytes();
        let split_at = line.find('图').expect("line should contain Chinese") + 1;
        let mut lines = framer.push(&bytes[..split_at]);
        lines.extend(framer.push(&bytes[split_at..]));

        assert_eq!(lines, vec![line.as_bytes().to_vec()]);
    }

    #[test]
    fn when_line_exceeds_limit_then_framer_drops_it_and_keeps_next_line() {
        let mut framer = LineFramer::new(16);

        let lines = framer.push(b"this line is too long\n@fanyi:ok\n");

        assert_eq!(lines, vec![b"@fanyi:ok".to_vec()]);
    }

    #[test]
    fn when_protocol_is_missing_or_outdated_then_message_contains_rebuild_hint() {
        let missing = unsupported_protocol_message(None).expect("missing protocol should fail");
        let outdated = unsupported_protocol_message(Some(1)).expect("old protocol should fail");

        assert!(missing.contains(OCR_REBUILD_HINT));
        assert_eq!(
            outdated,
            format!("unsupported OCR sidecar protocol version 1 (expected 2); {OCR_REBUILD_HINT}")
        );
    }

    #[test]
    fn when_formatting_stderr_lines_then_json_logs_include_level_and_raw_lines_survive() {
        let json_line = format_stderr_line(br#"{"type":"warn","message":"slow"}"#);
        let native_line = format_stderr_line(b"native traceback");

        assert_eq!(json_line, "[OCR] warn: slow");
        assert_eq!(native_line, "[OCR] native traceback");
    }

    #[tokio::test]
    async fn when_starting_then_status_moves_from_startup_to_available_on_model_ready() {
        let Harness {
            service,
            fake,
            emitter,
            temp: _temp,
        } = harness();

        service.start().await.expect("sidecar should start");
        let startup_status = service.status();
        fake.emit_ready(0);
        settle().await;

        assert_eq!(startup_status, OcrStatus::Startup);
        assert_eq!(emitter.statuses(), vec![OcrStatus::Available]);
    }

    #[tokio::test]
    async fn when_model_ready_reports_old_protocol_then_request_rejects_with_rebuild_hint() {
        let Harness {
            service,
            fake,
            emitter: _emitter,
            temp: _temp,
        } = harness();
        service.start().await.expect("sidecar should start");
        let request = start_request(&service).await;

        fake.emit_stdout(0, "@fanyi:{\"action\":\"model_ready\",\"protocol\":1}\n");
        let error = request
            .await
            .expect("task")
            .expect_err("old protocol should fail");

        assert_eq!(service.status(), OcrStatus::Unavailable);
        assert!(error.contains(OCR_REBUILD_HINT));
    }

    #[tokio::test]
    async fn when_model_ready_omits_protocol_then_request_rejects_with_rebuild_hint() {
        let Harness {
            service,
            fake,
            emitter: _emitter,
            temp: _temp,
        } = harness();
        service.start().await.expect("sidecar should start");
        let request = start_request(&service).await;

        fake.emit_stdout(0, "@fanyi:{\"action\":\"model_ready\"}\n");
        let error = request
            .await
            .expect("task")
            .expect_err("missing protocol should fail");

        assert_eq!(service.status(), OcrStatus::Unavailable);
        assert_eq!(
            error,
            format!("OCR sidecar did not report a protocol version; {OCR_REBUILD_HINT}")
        );
    }

    #[tokio::test]
    async fn when_sidecar_exits_before_handshake_then_request_rejects_with_rebuild_hint() {
        let Harness {
            service,
            fake,
            emitter: _emitter,
            temp: _temp,
        } = harness();
        service.start().await.expect("sidecar should start");
        let request = start_request(&service).await;

        fake.emit_exited(0, Some(1));
        let error = request
            .await
            .expect("task")
            .expect_err("exit should fail handshake");

        assert_eq!(service.status(), OcrStatus::Unavailable);
        assert_eq!(
            error,
            format!(
                "OCR sidecar exited before completing the protocol handshake (code: Some(1)); {OCR_REBUILD_HINT}"
            )
        );
    }

    #[tokio::test]
    async fn when_ocr_succeeds_then_result_is_returned_and_temp_image_is_deleted() {
        let Harness {
            service,
            fake,
            emitter: _emitter,
            temp,
        } = harness();
        start_ready(&service, &fake).await;
        let request = start_ready_request(&service, &fake, 1).await;
        let image_path = fake.image_path(0);
        let existed = image_path.exists();

        fake.emit_result(0);
        let result = request.await.expect("task").expect("ocr result");

        assert_eq!([existed, image_path.exists()], [true, false]);
        assert!(image_path.starts_with(temp.image_dir()));
        assert_eq!(result, sample_result());
    }

    #[tokio::test(start_paused = true)]
    async fn when_request_times_out_then_temp_image_is_deleted_and_error_is_returned() {
        let Harness {
            service,
            fake,
            emitter: _emitter,
            temp: _temp,
        } = harness();
        start_ready(&service, &fake).await;
        let request = start_ready_request(&service, &fake, 1).await;
        let image_path = fake.image_path(0);
        let existed = image_path.exists();

        tokio::time::advance(OCR_REQUEST_TIMEOUT + std::time::Duration::from_millis(1)).await;
        let error = request
            .await
            .expect("task")
            .expect_err("request should time out");

        assert_eq!(error, "OCR request timed out after 30000 ms");
        assert_eq!([existed, image_path.exists()], [true, false]);
    }

    #[tokio::test]
    async fn when_python_reports_error_then_request_rejects_and_service_stays_available() {
        let Harness {
            service,
            fake,
            emitter: _emitter,
            temp: _temp,
        } = harness();
        start_ready(&service, &fake).await;
        let request = start_ready_request(&service, &fake, 1).await;
        let image_path = fake.image_path(0);
        let existed = image_path.exists();

        fake.emit_error(0, "Invalid image path");
        let error = request
            .await
            .expect("task")
            .expect_err("error payload should fail");

        assert_eq!(error, "Invalid image path");
        assert_eq!(service.status(), OcrStatus::Available);
        assert_eq!([existed, image_path.exists()], [true, false]);
    }

    #[tokio::test]
    async fn when_shutdown_is_requested_then_exit_is_sent_and_status_is_shutdown() {
        let Harness {
            service,
            fake,
            emitter,
            temp: _temp,
        } = harness();
        start_ready(&service, &fake).await;
        let shutdown_service = service.clone();
        let shutdown = tokio::spawn(async move { shutdown_service.shutdown().await });
        settle().await;
        let exit_written = fake
            .writes()
            .last()
            .is_some_and(|line| line == r#"{"action":"exit"}"#);

        fake.emit_exited(0, Some(0));
        shutdown.await.expect("shutdown task should finish");

        assert_eq!(service.status(), OcrStatus::Shutdown);
        assert!(exit_written);
        assert_eq!(
            emitter.statuses(),
            vec![OcrStatus::Available, OcrStatus::Shutdown]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn when_idle_for_fifteen_minutes_then_sidecar_is_stopped_and_killed() {
        let Harness {
            service,
            fake,
            emitter: _emitter,
            temp: _temp,
        } = harness();
        start_ready(&service, &fake).await;

        finish_idle_shutdown().await;

        assert_eq!(service.status(), OcrStatus::Shutdown);
        assert_eq!(
            fake.writes().last().map(String::as_str),
            Some(r#"{"action":"exit"}"#)
        );
        assert_eq!(fake.kill_count(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn when_request_is_in_flight_then_idle_shutdown_does_not_stop_sidecar() {
        let Harness {
            service,
            fake,
            emitter: _emitter,
            temp: _temp,
        } = harness();
        start_ready(&service, &fake).await;
        tokio::time::advance(OCR_IDLE_SHUTDOWN - std::time::Duration::from_secs(1)).await;
        let request = start_ready_request(&service, &fake, 1).await;

        tokio::time::advance(std::time::Duration::from_secs(2)).await;
        settle().await;

        assert_eq!(service.status(), OcrStatus::Available);
        assert!(!fake
            .writes()
            .iter()
            .any(|line| line == r#"{"action":"exit"}"#));

        fake.emit_result(0);
        request
            .await
            .expect("task")
            .expect("request should resolve after result");
    }

    #[tokio::test(start_paused = true)]
    async fn when_request_arrives_after_idle_shutdown_then_new_process_serves_it() {
        let Harness {
            service,
            fake,
            emitter: _emitter,
            temp: _temp,
        } = harness();
        start_ready(&service, &fake).await;
        finish_idle_shutdown().await;

        let request = start_request(&service).await;
        complete_handshake(&fake, 1).await;
        wait_for_writes(&fake, 2).await;
        fake.emit_result(1);
        let result = request.await.expect("task").expect("restarted request");

        assert_eq!(fake.spawn_count(), 2);
        assert_eq!(result, sample_result());
    }
}
