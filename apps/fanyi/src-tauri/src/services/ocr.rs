//! Native in-process OCR using `ocr-rs` 2.4.1 + MNN and the bundled
//! PP-OCRv6 small models. See `docs/adr/0005-native-ocr.md`.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use image::ImageFormat;
use ocr_rs::{OcrEngine as MnnEngine, OcrResult_};
use serde::{Deserialize, Serialize};
use tauri::ipc::{InvokeBody, Request};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Notify;

use crate::services::dictionary::{DictionaryEntry, DictionaryService};

pub const OCR_STATUS_EVENT: &str = "ocr-status-changed";
pub const OCR_MODEL_PROFILE_ID: &str = "v6-small";
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(3);
const SHUTDOWN_ERROR: &str = "OCR service is shut down";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OcrStatus {
    Startup,
    Available,
    Unavailable,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrResultItem {
    pub coordinates: Vec<Vec<i32>>,
    pub text: String,
    pub confidence: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OcrResult {
    pub results: Vec<OcrResultItem>,
    pub segmented_text: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrResponse {
    pub ocr_result: OcrResult,
    pub translations: Vec<DictionaryEntry>,
}

/// Model profile paths relative to the `resources/ocr` directory. A profile
/// pairs one detector with a recognizer/charset, so future language packs can
/// swap recognizers while reusing the shared detector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OcrModelProfile {
    pub id: &'static str,
    pub detector: &'static str,
    pub recognizer: &'static str,
    pub charset: &'static str,
}

pub const PP_OCR_V6_SMALL: OcrModelProfile = OcrModelProfile {
    id: OCR_MODEL_PROFILE_ID,
    detector: "v6-small/PP-OCRv6_small_det.mnn",
    recognizer: "v6-small/PP-OCRv6_small_rec.mnn",
    charset: "v6-small/ppocr_keys_v6_small.txt",
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrModelPaths {
    pub detector: PathBuf,
    pub recognizer: PathBuf,
    pub charset: PathBuf,
}

impl OcrModelProfile {
    pub fn resolve(&self, resources_dir: &Path) -> OcrModelPaths {
        let ocr_root = resources_dir.join("ocr");
        OcrModelPaths {
            detector: ocr_root.join(self.detector),
            recognizer: ocr_root.join(self.recognizer),
            charset: ocr_root.join(self.charset),
        }
    }
}

pub trait OcrEngine: Send + Sync {
    fn recognize_png(&self, png: &[u8]) -> Result<OcrResult, String>;
}

#[derive(Debug, Clone, PartialEq)]
struct RawOcrItem {
    text: String,
    confidence: f32,
    rect_left: i32,
    rect_top: i32,
    rect_width: u32,
    rect_height: u32,
    points: Option<[[f32; 2]; 4]>,
}

impl From<OcrResult_> for RawOcrItem {
    fn from(item: OcrResult_) -> Self {
        let points = item
            .bbox
            .points
            .map(|points| points.map(|point| [point.x, point.y]));
        Self {
            text: item.text,
            confidence: item.confidence,
            rect_left: item.bbox.rect.left(),
            rect_top: item.bbox.rect.top(),
            rect_width: item.bbox.rect.width(),
            rect_height: item.bbox.rect.height(),
            points,
        }
    }
}

fn rounded_point(point: [f32; 2]) -> Vec<i32> {
    vec![
        point[0].round().max(0.0) as i32,
        point[1].round().max(0.0) as i32,
    ]
}

fn raw_item_coordinates(item: &RawOcrItem) -> Vec<Vec<i32>> {
    if let Some(points) = item.points {
        return points.into_iter().map(rounded_point).collect();
    }

    let left = item.rect_left.max(0);
    let top = item.rect_top.max(0);
    let right_offset = i32::try_from(item.rect_width.saturating_sub(1)).unwrap_or(i32::MAX);
    let bottom_offset = i32::try_from(item.rect_height.saturating_sub(1)).unwrap_or(i32::MAX);
    let right = left.saturating_add(right_offset);
    let bottom = top.saturating_add(bottom_offset);
    vec![
        vec![left, top],
        vec![right, top],
        vec![right, bottom],
        vec![left, bottom],
    ]
}

fn map_ocr_items(items: impl IntoIterator<Item = RawOcrItem>) -> OcrResult {
    OcrResult {
        results: items
            .into_iter()
            .map(|item| OcrResultItem {
                coordinates: raw_item_coordinates(&item),
                text: item.text,
                confidence: item.confidence,
            })
            .collect(),
        segmented_text: Vec::new(),
    }
}

fn validate_model_file(label: &str, path: &Path) -> Result<(), String> {
    let metadata = fs::metadata(path).map_err(|error| match error.kind() {
        ErrorKind::NotFound => format!("missing OCR {label} file: {}", path.display()),
        _ => format!(
            "failed to read OCR {label} file {}: {error}",
            path.display()
        ),
    })?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(format!(
            "invalid OCR {label} file: {} (empty or not a regular file)",
            path.display()
        ));
    }
    Ok(())
}

pub struct MnnOcrEngine {
    engine: MnnEngine,
}

impl MnnOcrEngine {
    pub fn load(resources_dir: &Path, profile: &OcrModelProfile) -> Result<Self, String> {
        let paths = profile.resolve(resources_dir);
        validate_model_file("detector", &paths.detector)?;
        validate_model_file("recognizer", &paths.recognizer)?;
        validate_model_file("charset", &paths.charset)?;

        let engine = MnnEngine::new(&paths.detector, &paths.recognizer, &paths.charset, None)
            .map_err(|error| {
                format!("failed to load OCR model profile `{}`: {error}", profile.id)
            })?;
        Ok(Self { engine })
    }
}

impl OcrEngine for MnnOcrEngine {
    fn recognize_png(&self, png: &[u8]) -> Result<OcrResult, String> {
        if png.is_empty() {
            return Err("OCR screenshot is empty".to_string());
        }
        let image = image::load_from_memory_with_format(png, ImageFormat::Png)
            .map_err(|error| format!("failed to decode OCR screenshot PNG: {error}"))?;
        let items = self
            .engine
            .recognize(&image)
            .map_err(|error| format!("OCR recognition failed: {error}"))?;
        Ok(map_ocr_items(items.into_iter().map(RawOcrItem::from)))
    }
}

pub type EngineFactory = Arc<dyn Fn() -> Result<Arc<dyn OcrEngine>, String> + Send + Sync>;
pub type StatusListener = Arc<dyn Fn(OcrStatus) + Send + Sync>;

struct Lifecycle {
    status: OcrStatus,
    engine: Option<Arc<dyn OcrEngine>>,
    in_flight: usize,
}

struct ServiceInner {
    factory: EngineFactory,
    listener: StatusListener,
    request_timeout: Duration,
    lifecycle: Mutex<Lifecycle>,
    init_gate: tokio::sync::Mutex<()>,
    inference_gate: Mutex<()>,
    idle: Notify,
}

struct InFlightGuard {
    inner: Arc<ServiceInner>,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let remaining = {
            let mut lifecycle = self.inner.lifecycle();
            lifecycle.in_flight = lifecycle.in_flight.saturating_sub(1);
            lifecycle.in_flight
        };
        if remaining == 0 {
            self.inner.idle.notify_waiters();
        }
    }
}

impl ServiceInner {
    fn lifecycle(&self) -> std::sync::MutexGuard<'_, Lifecycle> {
        self.lifecycle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn status(&self) -> OcrStatus {
        self.lifecycle().status
    }

    fn notify(&self, status: OcrStatus) {
        (self.listener)(status);
    }

    fn current_engine(&self) -> Result<Option<Arc<dyn OcrEngine>>, String> {
        let lifecycle = self.lifecycle();
        if lifecycle.status == OcrStatus::Shutdown {
            return Err(SHUTDOWN_ERROR.to_string());
        }
        Ok(lifecycle.engine.clone())
    }

    fn prepare_init(&self) -> Result<(), String> {
        let changed = {
            let mut lifecycle = self.lifecycle();
            if lifecycle.status == OcrStatus::Shutdown {
                return Err(SHUTDOWN_ERROR.to_string());
            }
            if lifecycle.engine.is_some() || lifecycle.status == OcrStatus::Startup {
                false
            } else {
                lifecycle.status = OcrStatus::Startup;
                true
            }
        };
        if changed {
            self.notify(OcrStatus::Startup);
        }
        Ok(())
    }

    fn finish_init(
        &self,
        result: Result<Arc<dyn OcrEngine>, String>,
    ) -> Result<Arc<dyn OcrEngine>, String> {
        match result {
            Ok(engine) => {
                let mut lifecycle = self.lifecycle();
                if lifecycle.status == OcrStatus::Shutdown {
                    return Err(SHUTDOWN_ERROR.to_string());
                }
                lifecycle.engine = Some(Arc::clone(&engine));
                lifecycle.status = OcrStatus::Available;
                drop(lifecycle);
                self.notify(OcrStatus::Available);
                Ok(engine)
            }
            Err(error) => {
                let mut lifecycle = self.lifecycle();
                if lifecycle.status == OcrStatus::Shutdown {
                    return Err(SHUTDOWN_ERROR.to_string());
                }
                lifecycle.engine = None;
                lifecycle.status = OcrStatus::Unavailable;
                drop(lifecycle);
                self.notify(OcrStatus::Unavailable);
                Err(error)
            }
        }
    }
}

/// Managed OCR service: initializes the engine lazily or in the background,
/// serializes inference requests, and drains in-flight work on shutdown.
#[derive(Clone)]
pub struct OcrService {
    inner: Arc<ServiceInner>,
}

impl OcrService {
    pub fn new(factory: EngineFactory, listener: StatusListener) -> Self {
        Self::with_timeout(factory, listener, DEFAULT_REQUEST_TIMEOUT)
    }

    pub fn with_timeout(
        factory: EngineFactory,
        listener: StatusListener,
        request_timeout: Duration,
    ) -> Self {
        Self {
            inner: Arc::new(ServiceInner {
                factory,
                listener,
                request_timeout,
                lifecycle: Mutex::new(Lifecycle {
                    status: OcrStatus::Startup,
                    engine: None,
                    in_flight: 0,
                }),
                init_gate: tokio::sync::Mutex::new(()),
                inference_gate: Mutex::new(()),
                idle: Notify::new(),
            }),
        }
    }

    pub fn status(&self) -> OcrStatus {
        self.inner.status()
    }

    /// Starts engine loading without blocking the Tauri runtime. Requests made
    /// while loading await the same initialization attempt.
    pub fn start_background_init(&self) {
        let service = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(error) = service.ensure_engine().await {
                eprintln!("OCR service failed to initialize: {error}");
            }
        });
    }

    async fn ensure_engine(&self) -> Result<Arc<dyn OcrEngine>, String> {
        if let Some(engine) = self.inner.current_engine()? {
            return Ok(engine);
        }

        let _init_guard = self.inner.init_gate.lock().await;
        if let Some(engine) = self.inner.current_engine()? {
            return Ok(engine);
        }
        self.inner.prepare_init()?;

        let factory = Arc::clone(&self.inner.factory);
        let result = match tokio::task::spawn_blocking(move || factory()).await {
            Ok(result) => result,
            Err(error) => Err(format!("OCR initialization task failed: {error}")),
        };
        self.inner.finish_init(result)
    }

    fn begin_in_flight(&self) -> Result<InFlightGuard, String> {
        let mut lifecycle = self.inner.lifecycle();
        if lifecycle.status == OcrStatus::Shutdown {
            return Err(SHUTDOWN_ERROR.to_string());
        }
        lifecycle.in_flight += 1;
        drop(lifecycle);
        Ok(InFlightGuard {
            inner: Arc::clone(&self.inner),
        })
    }

    pub async fn recognize_png(&self, png: Vec<u8>) -> Result<OcrResult, String> {
        let engine = self.ensure_engine().await?;
        let guard = self.begin_in_flight()?;
        let inner = Arc::clone(&self.inner);
        let timeout = inner.request_timeout;

        let task = tokio::task::spawn_blocking(move || {
            let _guard = guard;
            let _serial = inner
                .inference_gate
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            engine.recognize_png(&png)
        });

        match tokio::time::timeout(timeout, task).await {
            Ok(Ok(result)) => result,
            Ok(Err(error)) => Err(format!("OCR worker task failed: {error}")),
            Err(_) => Err(format!(
                "OCR request timed out after {} ms",
                timeout.as_millis()
            )),
        }
    }

    async fn wait_for_idle(&self) {
        loop {
            let notified = self.inner.idle.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let idle = self.inner.lifecycle().in_flight == 0;
            if idle {
                return;
            }
            notified.await;
        }
    }

    /// Prevents new work, emits the shutdown status, and waits for any
    /// in-flight request (up to the shutdown grace period).
    pub async fn shutdown(&self) {
        let changed = {
            let mut lifecycle = self.inner.lifecycle();
            if lifecycle.status == OcrStatus::Shutdown {
                false
            } else {
                lifecycle.status = OcrStatus::Shutdown;
                true
            }
        };
        if !changed {
            return;
        }

        self.inner.notify(OcrStatus::Shutdown);
        if tokio::time::timeout(SHUTDOWN_GRACE, self.wait_for_idle())
            .await
            .is_err()
        {
            eprintln!(
                "OCR service shutdown timed out after {} ms with requests still running",
                SHUTDOWN_GRACE.as_millis()
            );
        }
        self.inner.lifecycle().engine = None;
    }
}

/// Resolves bundled OCR models from the Tauri resource directory (or the
/// manifest resources tree in dev) and builds the managed service.
pub fn create_service(app: &AppHandle) -> Result<OcrService, String> {
    let resources_dir = if tauri::is_dev() {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources")
    } else {
        app.path()
            .resource_dir()
            .map_err(|error| format!("failed to resolve the resource directory: {error}"))?
    };

    let factory: EngineFactory = Arc::new(move || {
        MnnOcrEngine::load(&resources_dir, &PP_OCR_V6_SMALL)
            .map(|engine| Arc::new(engine) as Arc<dyn OcrEngine>)
    });
    let app_handle = app.clone();
    let listener: StatusListener = Arc::new(move |status| {
        if let Err(error) = app_handle.emit(OCR_STATUS_EVENT, status) {
            eprintln!("failed to emit {OCR_STATUS_EVENT}: {error}");
        }
    });
    Ok(OcrService::new(factory, listener))
}

#[tauri::command]
pub fn get_ocr_status(service: State<'_, OcrService>) -> OcrStatus {
    service.status()
}

async fn recognize_and_translate(
    ocr: &OcrService,
    dictionary: &DictionaryService,
    png: Vec<u8>,
) -> Result<OcrResponse, String> {
    let mut ocr_result = ocr.recognize_png(png).await?;
    let combined_text: String = ocr_result
        .results
        .iter()
        .map(|item| item.text.as_str())
        .collect();
    let segmented_text = dictionary.segment_text(&combined_text).await?;
    ocr_result.segmented_text = segmented_text;
    let translations = dictionary
        .entries_for_words(&ocr_result.segmented_text)
        .await?;
    Ok(OcrResponse {
        ocr_result,
        translations,
    })
}

#[tauri::command]
pub async fn perform_ocr_with_screenshot(
    request: Request<'_>,
    service: State<'_, OcrService>,
    dictionary: State<'_, DictionaryService>,
) -> Result<OcrResponse, String> {
    let png = match request.body() {
        InvokeBody::Raw(bytes) => bytes.clone(),
        _ => return Err("perform_ocr_with_screenshot expects a raw PNG body".to_string()),
    };
    if png.is_empty() {
        return Err("perform_ocr_with_screenshot received an empty screenshot".to_string());
    }

    recognize_and_translate(service.inner(), dictionary.inner(), png)
        .await
        .map_err(|error| {
            eprintln!("OCR request failed: {error}");
            error
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Condvar;
    use tokio::sync::mpsc as tokio_mpsc;
    use uuid::Uuid;

    struct FnEngine<F> {
        recognize: F,
    }

    impl<F> OcrEngine for FnEngine<F>
    where
        F: Fn(&[u8]) -> Result<OcrResult, String> + Send + Sync,
    {
        fn recognize_png(&self, png: &[u8]) -> Result<OcrResult, String> {
            (self.recognize)(png)
        }
    }

    fn ok_text(text: &str) -> OcrResult {
        OcrResult {
            results: vec![OcrResultItem {
                coordinates: vec![vec![0, 0], vec![10, 0], vec![10, 10], vec![0, 10]],
                text: text.to_string(),
                confidence: 0.98,
            }],
            segmented_text: Vec::new(),
        }
    }

    fn recording_listener() -> (StatusListener, tokio_mpsc::UnboundedReceiver<OcrStatus>) {
        let (sender, receiver) = tokio_mpsc::unbounded_channel();
        let listener: StatusListener = Arc::new(move |status| {
            let _ = sender.send(status);
        });
        (listener, receiver)
    }

    fn static_engine_factory(text: &'static str) -> EngineFactory {
        Arc::new(move || {
            Ok(Arc::new(FnEngine {
                recognize: move |_png: &[u8]| Ok(ok_text(text)),
            }) as Arc<dyn OcrEngine>)
        })
    }

    struct GateState {
        active: usize,
        max_active: usize,
        released: bool,
    }

    struct GateEngine {
        state: Mutex<GateState>,
        condvar: Condvar,
        entered: tokio_mpsc::UnboundedSender<()>,
    }

    impl GateEngine {
        fn new() -> (Arc<Self>, tokio_mpsc::UnboundedReceiver<()>) {
            let (sender, receiver) = tokio_mpsc::unbounded_channel();
            let engine = Arc::new(Self {
                state: Mutex::new(GateState {
                    active: 0,
                    max_active: 0,
                    released: false,
                }),
                condvar: Condvar::new(),
                entered: sender,
            });
            (engine, receiver)
        }

        fn release(&self) {
            let mut state = self.state.lock().expect("gate state lock");
            state.released = true;
            self.condvar.notify_all();
        }

        fn max_active(&self) -> usize {
            self.state.lock().expect("gate state lock").max_active
        }
    }

    impl OcrEngine for GateEngine {
        fn recognize_png(&self, _png: &[u8]) -> Result<OcrResult, String> {
            let mut state = self.state.lock().expect("gate state lock");
            state.active += 1;
            state.max_active = state.max_active.max(state.active);
            let _ = self.entered.send(());
            while !state.released {
                state = self.condvar.wait(state).expect("gate wait");
            }
            state.active -= 1;
            Ok(ok_text("顺序完成"))
        }
    }

    fn gate_service(engine: &Arc<GateEngine>, listener: StatusListener) -> OcrService {
        let shared = Arc::clone(engine);
        let factory: EngineFactory =
            Arc::new(move || Ok(Arc::clone(&shared) as Arc<dyn OcrEngine>));
        OcrService::new(factory, listener)
    }

    fn gate_service_with_events() -> (
        OcrService,
        Arc<GateEngine>,
        tokio_mpsc::UnboundedReceiver<()>,
        tokio_mpsc::UnboundedReceiver<OcrStatus>,
    ) {
        let (listener, events) = recording_listener();
        let (engine, entered) = GateEngine::new();
        let service = gate_service(&engine, listener);
        (service, engine, entered, events)
    }

    fn spawn_ocr(service: &OcrService) -> tokio::task::JoinHandle<Result<OcrResult, String>> {
        let service = service.clone();
        tokio::spawn(async move { service.recognize_png(vec![1]).await })
    }

    #[tokio::test]
    async fn when_ocr_is_requested_before_initialization_then_engine_loads_once() {
        // Arrange
        let (listener, _events) = recording_listener();
        let init_count = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&init_count);
        let factory: EngineFactory = Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::new(FnEngine {
                recognize: |_png: &[u8]| Ok(ok_text("你好世界")),
            }) as Arc<dyn OcrEngine>)
        });
        let service = OcrService::new(factory, listener);

        // Act
        let first = service
            .recognize_png(vec![1])
            .await
            .expect("first OCR should succeed");
        let second = service
            .recognize_png(vec![1])
            .await
            .expect("second OCR should succeed");

        // Assert
        assert_eq!(second, first);
        assert_eq!(first.results[0].text, "你好世界");
        assert_eq!(init_count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn when_initialization_fails_then_next_request_retries_and_succeeds() {
        // Arrange
        let (listener, _events) = recording_listener();
        let outcomes = Arc::new(Mutex::new(VecDeque::from([
            Err("missing OCR detector file: PP-OCRv6_small_det.mnn".to_string()),
            Ok(Arc::new(FnEngine {
                recognize: |_png: &[u8]| Ok(ok_text("重试成功")),
            }) as Arc<dyn OcrEngine>),
        ])));
        let queue = Arc::clone(&outcomes);
        let factory: EngineFactory = Arc::new(move || {
            queue
                .lock()
                .expect("outcome queue lock")
                .pop_front()
                .expect("factory outcome")
        });
        let service = OcrService::new(factory, listener);

        // Act
        let failed = service.recognize_png(vec![1]).await;
        let status_after_failure = service.status();
        let retried = service.recognize_png(vec![1]).await;

        // Assert
        assert_eq!(
            failed,
            Err("missing OCR detector file: PP-OCRv6_small_det.mnn".to_string())
        );
        assert_eq!(status_after_failure, OcrStatus::Unavailable);
        assert_eq!(retried, Ok(ok_text("重试成功")));
    }

    #[tokio::test]
    async fn when_background_initialization_succeeds_then_available_event_is_emitted() {
        // Arrange
        let (listener, mut events) = recording_listener();
        let service = OcrService::new(static_engine_factory("你好世界"), listener);

        // Act
        service.start_background_init();
        let event = events.recv().await;

        // Assert
        assert_eq!(event, Some(OcrStatus::Available));
        assert_eq!(service.status(), OcrStatus::Available);
    }

    #[tokio::test]
    async fn when_two_ocr_requests_arrive_together_then_inference_is_serialized() {
        // Arrange
        let (service, engine, mut entered, _events) = gate_service_with_events();
        let first = spawn_ocr(&service);
        entered
            .recv()
            .await
            .expect("first request should enter engine");

        // Act
        let second = spawn_ocr(&service);
        let second_entered_while_first_blocked =
            tokio::time::timeout(Duration::from_millis(150), entered.recv())
                .await
                .is_ok();
        engine.release();
        let first_result = first
            .await
            .expect("first task joins")
            .expect("first OCR succeeds");
        let second_result = second
            .await
            .expect("second task joins")
            .expect("second OCR succeeds");

        // Assert
        assert!(!second_entered_while_first_blocked);
        assert_eq!(engine.max_active(), 1);
        assert_eq!(first_result, second_result);
    }

    #[tokio::test]
    async fn when_inference_exceeds_the_timeout_then_the_request_reports_a_timeout() {
        // Arrange
        let (listener, _events) = recording_listener();
        let (engine, mut entered) = GateEngine::new();
        let service = OcrService::with_timeout(
            Arc::new({
                let shared = Arc::clone(&engine);
                move || Ok(Arc::clone(&shared) as Arc<dyn OcrEngine>)
            }),
            listener,
            Duration::from_millis(100),
        );
        let request = spawn_ocr(&service);
        entered.recv().await.expect("engine should be entered");

        // Act
        let timed_out = request.await.expect("request task joins");
        engine.release();
        service.shutdown().await;

        // Assert
        assert_eq!(
            timed_out,
            Err("OCR request timed out after 100 ms".to_string())
        );
    }

    #[tokio::test]
    async fn when_shutting_down_then_new_requests_fail_and_in_flight_request_completes() {
        // Arrange
        let (service, engine, mut entered, mut events) = gate_service_with_events();
        let request = spawn_ocr(&service);
        entered.recv().await.expect("engine entry");
        events.recv().await.expect("available event");

        // Act
        let shutdown_service = service.clone();
        let shutdown = tokio::spawn(async move { shutdown_service.shutdown().await });
        events.recv().await.expect("shutdown event");
        let rejected = service.recognize_png(vec![1]).await;
        engine.release();
        let completed = request.await.expect("request joins");
        shutdown.await.expect("shutdown joins");

        // Assert
        assert_eq!(rejected, Err(SHUTDOWN_ERROR.to_string()));
        assert_eq!(completed, Ok(ok_text("顺序完成")));
        assert_eq!(service.status(), OcrStatus::Shutdown);
    }

    #[test]
    fn when_models_are_missing_then_engine_load_names_the_missing_file() {
        // Arrange
        let missing_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("missing-ocr-resources");
        let expected_path = PP_OCR_V6_SMALL.resolve(&missing_root).detector;

        // Act
        let error = MnnOcrEngine::load(&missing_root, &PP_OCR_V6_SMALL)
            .map(|_| ())
            .expect_err("missing models should fail");

        // Assert
        assert_eq!(
            error,
            format!("missing OCR detector file: {}", expected_path.display())
        );
    }

    #[test]
    fn when_a_model_path_is_not_a_regular_file_then_validation_reports_invalid() {
        // Arrange
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");

        // Act
        let error = validate_model_file("detector", &directory)
            .expect_err("a directory should not be a valid model file");

        // Assert
        assert_eq!(
            error,
            format!(
                "invalid OCR detector file: {} (empty or not a regular file)",
                directory.display()
            )
        );
    }

    #[test]
    fn when_mapping_a_polygon_item_then_rounded_points_and_confidence_are_preserved() {
        // Arrange
        let item = RawOcrItem {
            text: "你好世界".to_string(),
            confidence: 0.98,
            rect_left: 10,
            rect_top: 20,
            rect_width: 100,
            rect_height: 30,
            points: Some([[10.4, 20.6], [110.2, 20.4], [110.6, 50.5], [10.1, 50.2]]),
        };
        let expected = OcrResultItem {
            coordinates: vec![vec![10, 21], vec![110, 20], vec![111, 51], vec![10, 50]],
            text: "你好世界".to_string(),
            confidence: 0.98,
        };

        // Act
        let mapped = map_ocr_items([item]);

        // Assert
        assert_eq!(mapped.results, vec![expected]);
        assert!(mapped.segmented_text.is_empty());
    }

    #[test]
    fn when_mapping_a_rect_only_item_then_box_corners_are_used() {
        // Arrange
        let item = RawOcrItem {
            text: "欢迎使用".to_string(),
            confidence: 0.91,
            rect_left: 5,
            rect_top: 7,
            rect_width: 20,
            rect_height: 10,
            points: None,
        };
        let expected = OcrResultItem {
            coordinates: vec![vec![5, 7], vec![24, 7], vec![24, 16], vec![5, 16]],
            text: "欢迎使用".to_string(),
            confidence: 0.91,
        };

        // Act
        let mapped = map_ocr_items([item]);

        // Assert
        assert_eq!(mapped.results, vec![expected]);
    }

    #[test]
    fn when_serializing_an_ocr_response_then_json_matches_the_renderer_contract() {
        // Arrange
        let result = map_ocr_items([RawOcrItem {
            text: "你好世界".to_string(),
            confidence: 0.5,
            rect_left: 0,
            rect_top: 0,
            rect_width: 100,
            rect_height: 20,
            points: Some([[0.0, 0.0], [100.0, 0.0], [100.0, 20.0], [0.0, 20.0]]),
        }]);
        let response = OcrResponse {
            ocr_result: result,
            translations: Vec::new(),
        };

        // Act
        let json = serde_json::to_value(&response).expect("response should serialize");

        // Assert
        assert_eq!(
            json,
            serde_json::json!({
                "ocrResult": {
                    "results": [{
                        "coordinates": [[0, 0], [100, 0], [100, 20], [0, 20]],
                        "text": "你好世界",
                        "confidence": 0.5
                    }],
                    "segmented_text": []
                },
                "translations": []
            })
        );
    }

    #[test]
    fn when_serializing_ocr_statuses_then_renderer_wire_values_are_used() {
        // Arrange
        let statuses = [
            OcrStatus::Startup,
            OcrStatus::Available,
            OcrStatus::Unavailable,
            OcrStatus::Shutdown,
        ];

        // Act
        let json = serde_json::to_value(statuses).expect("statuses should serialize");

        // Assert
        assert_eq!(
            json,
            serde_json::json!(["startup", "available", "unavailable", "shutdown"])
        );
    }

    #[test]
    fn when_recognizing_safe_chinese_fixture_then_expected_lines_are_returned() {
        // Arrange
        let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
        let engine = MnnOcrEngine::load(&resources, &PP_OCR_V6_SMALL).expect("engine should load");
        let png = include_bytes!("../../tests/fixtures/ocr_safe_chinese.png");

        // Act
        let result = engine
            .recognize_png(png)
            .expect("fixture OCR should succeed");

        // Assert
        let text = result
            .results
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("你好世界"));
        assert!(text.contains("今天天气很好"));
        assert!(text.contains("欢迎使用翻译工具"));
    }

    #[test]
    fn when_screenshot_bytes_are_not_png_then_mnn_engine_reports_a_decode_error() {
        // Arrange
        let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
        let engine = MnnOcrEngine::load(&resources, &PP_OCR_V6_SMALL).expect("engine should load");

        // Act
        let error = engine
            .recognize_png(b"not a png")
            .expect_err("invalid PNG should fail");

        // Assert
        assert!(error.starts_with("failed to decode OCR screenshot PNG"));
    }

    struct TempDirectory {
        path: PathBuf,
    }

    impl TempDirectory {
        fn new() -> Self {
            Self {
                path: std::env::temp_dir().join(format!("fanyi-ocr-test-{}", Uuid::new_v4())),
            }
        }

        fn dictionaries_dir(&self) -> PathBuf {
            self.path.join("dictionaries")
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn test_dictionary_service(temp: &TempDirectory) -> DictionaryService {
        DictionaryService::new(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dictionary_sample.u8"),
            temp.dictionaries_dir(),
        )
    }

    fn text_items_factory(items: &'static [&'static str]) -> EngineFactory {
        Arc::new(move || {
            let items: Vec<String> = items.iter().map(|text| (*text).to_string()).collect();
            Ok(Arc::new(FnEngine {
                recognize: move |_png: &[u8]| {
                    Ok(OcrResult {
                        results: items
                            .iter()
                            .map(|text| OcrResultItem {
                                coordinates: vec![
                                    vec![0, 0],
                                    vec![10, 0],
                                    vec![10, 10],
                                    vec![0, 10],
                                ],
                                text: text.clone(),
                                confidence: 0.98,
                            })
                            .collect(),
                        segmented_text: Vec::new(),
                    })
                },
            }) as Arc<dyn OcrEngine>)
        })
    }

    fn mutable_text_factory(text: Arc<Mutex<String>>) -> EngineFactory {
        Arc::new(move || {
            let text = Arc::clone(&text);
            Ok(Arc::new(FnEngine {
                recognize: move |_png: &[u8]| {
                    let text = text.lock().expect("text lock").clone();
                    Ok(ok_text(&text))
                },
            }) as Arc<dyn OcrEngine>)
        })
    }

    async fn create_local_entry(
        dictionary: &DictionaryService,
        simplified: &str,
        traditional: &str,
    ) -> String {
        let local = dictionary
            .create_dictionary(crate::services::dictionary::CreateDictionaryPayload {
                name: "Local Words".to_string(),
                url: None,
            })
            .await
            .expect("local dictionary should be created");
        dictionary
            .create_dictionary_entry(
                &local.id,
                crate::services::dictionary::CreateDictionaryEntryPayload {
                    simplified: simplified.to_string(),
                    traditional: traditional.to_string(),
                    pinyin: "tian1 qi4 hen3 hao3".to_string(),
                    definitions: vec!["local definition".to_string()],
                },
            )
            .await
            .expect("local entry should be created");
        local.id
    }

    #[tokio::test]
    async fn when_ocr_returns_chinese_items_then_segmented_text_and_translations_use_dictionary() {
        // Arrange
        let (listener, _events) = recording_listener();
        let ocr = OcrService::new(text_items_factory(&["你好", "世界"]), listener);
        let temp = TempDirectory::new();
        let dictionary = test_dictionary_service(&temp);

        // Act
        let response = recognize_and_translate(&ocr, &dictionary, vec![1])
            .await
            .expect("OCR should succeed");

        // Assert
        assert_eq!(response.ocr_result.segmented_text, vec!["你好", "世界"]);
        assert_eq!(
            response
                .translations
                .iter()
                .map(|entry| entry.simplified.as_str())
                .collect::<Vec<_>>(),
            vec!["你好", "世界"]
        );
        assert_eq!(response.translations[0].definitions[0].definition, "hello");
    }

    #[tokio::test]
    async fn when_local_entry_is_created_then_ocr_segmentation_and_translations_use_it() {
        // Arrange
        let (listener, _events) = recording_listener();
        let text = Arc::new(Mutex::new("你好世界".to_string()));
        let ocr = OcrService::new(mutable_text_factory(text), listener);
        let temp = TempDirectory::new();
        let dictionary = test_dictionary_service(&temp);
        let baseline = recognize_and_translate(&ocr, &dictionary, vec![1])
            .await
            .expect("baseline OCR should succeed");
        create_local_entry(&dictionary, "你好世界", "你好世界").await;

        // Act
        let with_local = recognize_and_translate(&ocr, &dictionary, vec![1])
            .await
            .expect("local OCR should succeed");

        // Assert
        assert_eq!(baseline.ocr_result.segmented_text, vec!["你好", "世界"]);
        assert_eq!(with_local.ocr_result.segmented_text, vec!["你好世界"]);
        assert_eq!(with_local.translations[0].simplified, "你好世界");
    }

    #[tokio::test]
    async fn when_local_entry_is_updated_and_deleted_then_ocr_segmentation_follows_changes() {
        // Arrange
        let (listener, _events) = recording_listener();
        let text = Arc::new(Mutex::new("你好世界".to_string()));
        let ocr = OcrService::new(mutable_text_factory(Arc::clone(&text)), listener);
        let temp = TempDirectory::new();
        let dictionary = test_dictionary_service(&temp);
        let dictionary_id = create_local_entry(&dictionary, "你好世界", "你好世界").await;
        let entry = dictionary
            .entry_of_word("你好世界")
            .await
            .expect("lookup should succeed")
            .expect("entry should exist");
        let created = recognize_and_translate(&ocr, &dictionary, vec![1])
            .await
            .expect("created OCR should succeed");

        // Act
        dictionary
            .update_dictionary_entry(
                &dictionary_id,
                &entry.id,
                crate::services::dictionary::CreateDictionaryEntryPayload {
                    simplified: "世界你好".to_string(),
                    traditional: "世界你好".to_string(),
                    pinyin: "shi4 jie4 ni3 hao3".to_string(),
                    definitions: vec!["updated local definition".to_string()],
                },
            )
            .await
            .expect("update should succeed");
        *text.lock().expect("text lock") = "世界你好".to_string();
        let updated = recognize_and_translate(&ocr, &dictionary, vec![1])
            .await
            .expect("updated OCR should succeed");
        dictionary
            .delete_dictionary_entry(&dictionary_id, &entry.id)
            .await
            .expect("delete should succeed");
        let deleted = recognize_and_translate(&ocr, &dictionary, vec![1])
            .await
            .expect("deleted OCR should succeed");

        // Assert
        assert_eq!(created.ocr_result.segmented_text, vec!["你好世界"]);
        assert_eq!(updated.ocr_result.segmented_text, vec!["世界你好"]);
        assert_eq!(deleted.ocr_result.segmented_text, vec!["世界", "你好"]);
    }

    #[tokio::test]
    async fn when_ocr_recognition_fails_then_translation_processing_returns_the_same_error() {
        // Arrange
        let (listener, _events) = recording_listener();
        let factory: EngineFactory = Arc::new(|| {
            Ok(Arc::new(FnEngine {
                recognize: |_png: &[u8]| Err("recognition failed".to_string()),
            }) as Arc<dyn OcrEngine>)
        });
        let ocr = OcrService::new(factory, listener);
        let temp = TempDirectory::new();
        let dictionary = test_dictionary_service(&temp);

        // Act
        let result = recognize_and_translate(&ocr, &dictionary, vec![1]).await;

        // Assert
        assert_eq!(result, Err("recognition failed".to_string()));
    }

    #[tokio::test]
    async fn when_ocr_service_is_shutdown_then_requests_still_fail_with_shutdown_error() {
        // Arrange
        let (listener, _events) = recording_listener();
        let ocr = OcrService::new(text_items_factory(&["你好"]), listener);
        let temp = TempDirectory::new();
        let dictionary = test_dictionary_service(&temp);
        ocr.shutdown().await;

        // Act
        let result = recognize_and_translate(&ocr, &dictionary, vec![1]).await;

        // Assert
        assert_eq!(result, Err(SHUTDOWN_ERROR.to_string()));
    }

    #[test]
    fn when_serializing_an_ocr_response_with_translations_then_dictionary_entries_are_kept() {
        // Arrange
        let response = OcrResponse {
            ocr_result: OcrResult {
                results: Vec::new(),
                segmented_text: vec!["你好".to_string()],
            },
            translations: vec![DictionaryEntry {
                id: "entry-1".to_string(),
                traditional: "你好".to_string(),
                simplified: "你好".to_string(),
                pinyin: "nǐ hǎo".to_string(),
                definitions: vec![crate::services::dictionary::DictionaryDefinition {
                    definition: "hello".to_string(),
                    source_dictionary_name: "Local Words".to_string(),
                    dictionary_type: crate::services::dictionary::DictionaryType::Custom,
                    links: Vec::new(),
                }],
            }],
        };

        // Act
        let json = serde_json::to_value(&response).expect("response should serialize");

        // Assert
        assert_eq!(
            json["translations"][0]["definitions"][0]["sourceDictionaryName"],
            "Local Words"
        );
    }
}
