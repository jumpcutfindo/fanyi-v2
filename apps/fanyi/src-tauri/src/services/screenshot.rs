use std::cmp::Ordering;
use std::io::Cursor;
use std::sync::Arc;

use image::{imageops, ImageFormat, RgbaImage};
use serde::Serialize;
use tauri::async_runtime::Mutex;
use tauri::ipc::Response;
use tauri::State;
use xcap::{Monitor, Window};

use crate::services::presets::{
    Crop, CustomScreenshotPreset, ScreenshotOptions, ScreenshotSourceType,
};

/// Width of Electron's `desktopCapturer` thumbnail box. Preset crop rectangles
/// are stored in coordinates normalized to this box.
pub const TARGET_WIDTH: u32 = 2560;
/// Height of Electron's `desktopCapturer` thumbnail box.
pub const TARGET_HEIGHT: u32 = 1440;

const SCREEN_NOT_FOUND: &str = "No screen found to capture.";
const WINDOW_NOT_FOUND: &str = "No window found to capture.";

/// Shared `ScreenshotSource` renderer shape returned by `get_screenshot_sources`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotSource {
    #[serde(rename = "type")]
    pub source_type: ScreenshotSourceType,
    pub id: String,
    pub name: String,
    pub size: SourceSize,
}

/// Pixel dimensions reported for a screenshot source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SourceSize {
    pub width: u32,
    pub height: u32,
}

/// Serializes xcap enumeration and capture so concurrent preview queries and
/// future hotkey triggers cannot overlap expensive screen-capture calls.
#[derive(Debug, Clone, Default)]
pub struct ScreenshotService {
    lock: Arc<Mutex<()>>,
}

impl ScreenshotService {
    /// Creates a service with no captured state shared across commands.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enumerates monitors and capturable windows in a blocking worker.
    pub async fn list_sources(&self) -> Result<Vec<ScreenshotSource>, String> {
        self.run_blocking(list_sources_blocking).await
    }

    /// Captures, normalizes, crops, and PNG-encodes a screenshot for a preset.
    pub async fn capture_preset(&self, preset: &CustomScreenshotPreset) -> Result<Vec<u8>, String> {
        let options = preset.options.clone();
        self.run_blocking(move || capture_options_blocking(&options))
            .await
    }

    async fn run_blocking<T, F>(&self, task: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T, String> + Send + 'static,
    {
        let lock = Arc::clone(&self.lock);
        let _guard = lock.lock_owned().await;
        tauri::async_runtime::spawn_blocking(task)
            .await
            .map_err(|error| format!("screenshot task failed: {error}"))?
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceId {
    Screen(u32),
    Window(u32),
}

/// Parses Electron and xcap source ids. Trailing id segments are ignored so
/// Electron's `screen:<index>:0` / `window:<handle>:0` (and any other suffix)
/// keep resolving.
fn parse_source_id(raw: &str) -> Option<SourceId> {
    let mut parts = raw.split(':');
    let kind = parts.next()?;
    let handle = parts.next()?.parse::<u32>().ok()?;

    match kind {
        "screen" => Some(SourceId::Screen(handle)),
        "window" => Some(SourceId::Window(handle)),
        _ => None,
    }
}

/// Resolves a screen index against the primary-first monitor list. Unknown
/// indices fall back to the primary monitor, which is index 0.
fn resolve_screen_index(requested: u32, monitor_count: usize) -> Option<usize> {
    if monitor_count == 0 {
        return None;
    }

    let index = usize::try_from(requested).ok().unwrap_or(usize::MAX);
    Some(if index < monitor_count { index } else { 0 })
}

/// Resolves an Electron/xcap window handle to its position in the candidate
/// list. Missing windows do not fall back to another window.
fn resolve_window_index(handle: u32, window_handles: &[u32]) -> Option<usize> {
    window_handles
        .iter()
        .position(|candidate| *candidate == handle)
}

/// Fits a captured source inside the 2560x1440 coordinate box while preserving
/// its aspect ratio, matching Electron's thumbnail sizing (including upscaling
/// sources smaller than the box).
#[must_use]
fn fit_to_capture_space(width: u32, height: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (0, 0);
    }

    let scale = (f64::from(TARGET_WIDTH) / f64::from(width))
        .min(f64::from(TARGET_HEIGHT) / f64::from(height));
    let scaled_width = (f64::from(width) * scale)
        .round()
        .clamp(1.0, f64::from(TARGET_WIDTH));
    let scaled_height = (f64::from(height) * scale)
        .round()
        .clamp(1.0, f64::from(TARGET_HEIGHT));

    (scaled_width as u32, scaled_height as u32)
}

fn normalize_to_capture_space(image: RgbaImage) -> Result<RgbaImage, String> {
    let (width, height) = fit_to_capture_space(image.width(), image.height());
    if width == 0 || height == 0 {
        return Err("captured image has no pixels".to_string());
    }

    if (width, height) == image.dimensions() {
        return Ok(image);
    }

    Ok(imageops::resize(
        &image,
        width,
        height,
        imageops::FilterType::Triangle,
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PixelRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

/// Intersects a stored crop rectangle with the normalized image bounds.
/// Non-positive sizes and rectangles that miss the image are rejected; negative
/// origins and oversized edges are clamped like `nativeImage.crop`.
fn clamp_crop(crop: &Crop, image_width: u32, image_height: u32) -> Result<PixelRect, String> {
    if crop.width <= 0 || crop.height <= 0 {
        return Err(format!(
            "invalid crop rectangle: width and height must be positive ({}x{})",
            crop.width, crop.height
        ));
    }

    let max_x = i64::from(image_width);
    let max_y = i64::from(image_height);
    let left = crop.x.max(0);
    let top = crop.y.max(0);
    let right = crop.x.saturating_add(crop.width).min(max_x);
    let bottom = crop.y.saturating_add(crop.height).min(max_y);
    let width = right - left;
    let height = bottom - top;

    if width <= 0 || height <= 0 {
        return Err(format!(
            "crop rectangle ({}, {}, {}x{}) does not intersect the {image_width}x{image_height} captured image",
            crop.x, crop.y, crop.width, crop.height
        ));
    }

    Ok(PixelRect {
        x: left as u32,
        y: top as u32,
        width: width as u32,
        height: height as u32,
    })
}

fn apply_crop(image: &RgbaImage, crop: &Crop) -> Result<RgbaImage, String> {
    let rect = clamp_crop(crop, image.width(), image.height())?;
    Ok(imageops::crop_imm(image, rect.x, rect.y, rect.width, rect.height).to_image())
}

fn encode_png(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut cursor = Cursor::new(Vec::new());
    image
        .write_to(&mut cursor, ImageFormat::Png)
        .map_err(|error| format!("failed to encode screenshot PNG: {error}"))?;
    Ok(cursor.into_inner())
}

/// Normalizes a capture to the 2560x1440 crop space, applies the preset crop,
/// and encodes the result as PNG bytes.
fn render_capture(image: RgbaImage, crop: Option<&Crop>) -> Result<Vec<u8>, String> {
    let normalized = normalize_to_capture_space(image)?;
    let rendered = match crop {
        Some(crop) => apply_crop(&normalized, crop)?,
        None => normalized,
    };
    encode_png(&rendered)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MonitorMetadata {
    primary: bool,
    x: i32,
    y: i32,
    name: Option<String>,
    width: u32,
    height: u32,
}

struct MonitorRecord {
    monitor: Monitor,
    metadata: MonitorMetadata,
}

fn non_empty_trimmed(name: Option<String>) -> Option<String> {
    name.map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

fn monitor_display_name(friendly: Option<String>, device: Option<String>) -> Option<String> {
    non_empty_trimmed(friendly).or_else(|| non_empty_trimmed(device))
}

fn effective_monitor_name(name: Option<&str>, index: usize) -> String {
    match name {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => format!("Screen {}", index + 1),
    }
}

fn compare_monitor_metadata(left: &MonitorMetadata, right: &MonitorMetadata) -> Ordering {
    (!left.primary)
        .cmp(&(!right.primary))
        .then_with(|| left.x.cmp(&right.x))
        .then_with(|| left.y.cmp(&right.y))
        .then_with(|| left.name.cmp(&right.name))
        .then_with(|| left.width.cmp(&right.width))
        .then_with(|| left.height.cmp(&right.height))
}

fn read_monitor_metadata(monitor: &Monitor) -> Option<MonitorMetadata> {
    let width = monitor.width().ok()?;
    let height = monitor.height().ok()?;
    if width == 0 || height == 0 {
        return None;
    }

    Some(MonitorMetadata {
        primary: monitor.is_primary().unwrap_or(false),
        x: monitor.x().unwrap_or(0),
        y: monitor.y().unwrap_or(0),
        name: monitor_display_name(monitor.friendly_name().ok(), monitor.name().ok()),
        width,
        height,
    })
}

/// Lists valid monitors with the primary monitor first, then sorted by
/// position and name so assigned `screen:<index>:0` ids stay deterministic.
fn ordered_monitor_records() -> Result<Vec<MonitorRecord>, String> {
    let monitors =
        Monitor::all().map_err(|error| format!("failed to enumerate screens: {error}"))?;
    let mut records = Vec::with_capacity(monitors.len());

    for monitor in monitors {
        if let Some(metadata) = read_monitor_metadata(&monitor) {
            records.push(MonitorRecord { monitor, metadata });
        }
    }

    records.sort_by(|left, right| compare_monitor_metadata(&left.metadata, &right.metadata));
    Ok(records)
}

fn monitor_source(index: usize, metadata: &MonitorMetadata) -> ScreenshotSource {
    let (width, height) = fit_to_capture_space(metadata.width, metadata.height);
    ScreenshotSource {
        source_type: ScreenshotSourceType::Screen,
        id: format!("screen:{index}:0"),
        name: effective_monitor_name(metadata.name.as_deref(), index),
        size: SourceSize { width, height },
    }
}

fn window_source(handle: u32, title: &str, width: u32, height: u32) -> Option<ScreenshotSource> {
    let name = non_empty_trimmed(Some(title.to_string()))?;
    let (scaled_width, scaled_height) = fit_to_capture_space(width, height);
    if scaled_width == 0 || scaled_height == 0 {
        return None;
    }

    Some(ScreenshotSource {
        source_type: ScreenshotSourceType::Window,
        id: format!("window:{handle}:0"),
        name,
        size: SourceSize {
            width: scaled_width,
            height: scaled_height,
        },
    })
}

fn list_sources_blocking() -> Result<Vec<ScreenshotSource>, String> {
    let mut sources = Vec::new();

    let monitors = ordered_monitor_records()?;
    for (index, record) in monitors.iter().enumerate() {
        sources.push(monitor_source(index, &record.metadata));
    }

    let windows = Window::all().map_err(|error| format!("failed to enumerate windows: {error}"))?;
    let mut window_sources = Vec::new();
    for window in windows {
        if window.is_minimized().unwrap_or(false) {
            continue;
        }
        let Ok(handle) = window.id() else {
            continue;
        };
        let Ok(width) = window.width() else {
            continue;
        };
        let Ok(height) = window.height() else {
            continue;
        };
        let title = window.title().unwrap_or_default();
        if let Some(source) = window_source(handle, &title, width, height) {
            window_sources.push(source);
        }
    }
    window_sources.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.id.cmp(&right.id))
    });
    sources.extend(window_sources);

    Ok(sources)
}

fn capture_screen(source_id: &str) -> Result<RgbaImage, String> {
    let Some(SourceId::Screen(requested)) = parse_source_id(source_id) else {
        return Err(SCREEN_NOT_FOUND.to_string());
    };

    let records = ordered_monitor_records()?;
    let Some(index) = resolve_screen_index(requested, records.len()) else {
        return Err(SCREEN_NOT_FOUND.to_string());
    };
    let record = records
        .get(index)
        .ok_or_else(|| SCREEN_NOT_FOUND.to_string())?;

    record
        .monitor
        .capture_image()
        .map_err(|error| format!("failed to capture screen: {error}"))
}

fn capture_window(source_id: &str) -> Result<RgbaImage, String> {
    let Some(SourceId::Window(requested)) = parse_source_id(source_id) else {
        return Err(WINDOW_NOT_FOUND.to_string());
    };

    let windows = Window::all().map_err(|error| format!("failed to enumerate windows: {error}"))?;
    let mut candidates = Vec::with_capacity(windows.len());
    for window in windows {
        if window.is_minimized().unwrap_or(false) {
            continue;
        }
        if let Ok(handle) = window.id() {
            candidates.push((handle, window));
        }
    }

    let handles: Vec<u32> = candidates.iter().map(|(handle, _)| *handle).collect();
    let index =
        resolve_window_index(requested, &handles).ok_or_else(|| WINDOW_NOT_FOUND.to_string())?;
    let (_, window) = candidates
        .get(index)
        .ok_or_else(|| WINDOW_NOT_FOUND.to_string())?;

    window
        .capture_image()
        .map_err(|error| format!("failed to capture window: {error}"))
}

fn capture_options_blocking(options: &ScreenshotOptions) -> Result<Vec<u8>, String> {
    let captured = match options.source_type {
        ScreenshotSourceType::Screen => capture_screen(&options.source_id)?,
        ScreenshotSourceType::Window => capture_window(&options.source_id)?,
    };

    render_capture(captured, options.crop.as_ref())
}

/// Enumerates screens and windows as renderer-facing screenshot sources.
#[tauri::command]
pub async fn get_screenshot_sources(
    service: State<'_, ScreenshotService>,
) -> Result<Vec<ScreenshotSource>, String> {
    service.inner().clone().list_sources().await
}

/// Captures a screenshot for a preset and returns raw PNG bytes.
#[tauri::command]
pub async fn take_screenshot_with_preset(
    service: State<'_, ScreenshotService>,
    preset: CustomScreenshotPreset,
) -> Result<Response, String> {
    let bytes = service.inner().clone().capture_preset(&preset).await?;
    Ok(Response::new(bytes))
}

#[cfg(test)]
mod tests {
    use super::{
        apply_crop, clamp_crop, compare_monitor_metadata, effective_monitor_name, encode_png,
        fit_to_capture_space, monitor_source, parse_source_id, render_capture,
        resolve_screen_index, resolve_window_index, window_source, MonitorMetadata, PixelRect,
        SourceId, TARGET_HEIGHT, TARGET_WIDTH,
    };
    use crate::services::presets::{Crop, ScreenshotSourceType};
    use image::{ImageFormat, Rgba, RgbaImage};

    fn pixel(red: u8, green: u8, blue: u8) -> Rgba<u8> {
        Rgba([red, green, blue, 255])
    }

    /// Builds a 2560x1440 quadrant fixture in the normalized capture space.
    fn normalized_quadrants() -> RgbaImage {
        let mut image = RgbaImage::new(TARGET_WIDTH, TARGET_HEIGHT);
        let half_width = TARGET_WIDTH / 2;
        let half_height = TARGET_HEIGHT / 2;

        for (x, y, color) in image.enumerate_pixels_mut() {
            *color = match (x < half_width, y < half_height) {
                (true, true) => pixel(255, 0, 0),
                (false, true) => pixel(0, 255, 0),
                (true, false) => pixel(0, 0, 255),
                (false, false) => pixel(255, 255, 0),
            };
        }

        image
    }

    fn decode_png(bytes: &[u8]) -> RgbaImage {
        let image = image::load_from_memory_with_format(bytes, ImageFormat::Png)
            .expect("PNG should decode");
        image.to_rgba8()
    }

    #[test]
    fn fit_matches_the_2560x1440_box_for_screens_and_windows() {
        assert_eq!(fit_to_capture_space(2560, 1440), (2560, 1440));
        assert_eq!(fit_to_capture_space(1920, 1080), (2560, 1440));
        assert_eq!(fit_to_capture_space(3840, 2160), (2560, 1440));
        assert_eq!(fit_to_capture_space(1920, 1200), (2304, 1440));
        assert_eq!(fit_to_capture_space(1024, 768), (1920, 1440));
        assert_eq!(fit_to_capture_space(1600, 1440), (1600, 1440));
    }

    #[test]
    fn fit_upscales_small_sources_and_preserves_aspect_ratio() {
        assert_eq!(fit_to_capture_space(320, 200), (2304, 1440));
        assert_eq!(fit_to_capture_space(1, 1), (1440, 1440));
        assert_eq!(fit_to_capture_space(0, 100), (0, 0));
        assert_eq!(fit_to_capture_space(100, 0), (0, 0));
    }

    #[test]
    fn parse_accepts_electron_and_xcap_source_ids() {
        assert_eq!(parse_source_id("screen:0:0"), Some(SourceId::Screen(0)));
        assert_eq!(parse_source_id("screen:12:34"), Some(SourceId::Screen(12)));
        assert_eq!(
            parse_source_id("window:4242:0"),
            Some(SourceId::Window(4242))
        );
        assert_eq!(
            parse_source_id("window:13960910:1"),
            Some(SourceId::Window(13960910))
        );
        assert_eq!(parse_source_id("screen:0"), Some(SourceId::Screen(0)));
    }

    #[test]
    fn parse_rejects_unknown_or_malformed_source_ids() {
        for raw in [
            "",
            "screen",
            "screen:abc:0",
            "screen:-1:0",
            "display:0:0",
            "window:",
        ] {
            assert_eq!(parse_source_id(raw), None, "input {raw:?}");
        }
    }

    #[test]
    fn screen_resolution_falls_back_to_primary_when_index_is_unavailable() {
        assert_eq!(resolve_screen_index(0, 2), Some(0));
        assert_eq!(resolve_screen_index(1, 2), Some(1));
        assert_eq!(resolve_screen_index(7, 2), Some(0));
        assert_eq!(resolve_screen_index(0, 0), None);
    }

    #[test]
    fn window_resolution_requires_a_matching_handle() {
        let handles = [101, 202, 303];

        assert_eq!(resolve_window_index(202, &handles), Some(1));
        assert_eq!(resolve_window_index(999, &handles), None);
        assert_eq!(resolve_window_index(101, &[]), None);
    }

    #[test]
    fn monitor_order_puts_primary_first_then_position_and_name() {
        let mut monitors = [
            MonitorMetadata {
                primary: false,
                x: 1920,
                y: 0,
                name: Some("Right".to_string()),
                width: 1920,
                height: 1080,
            },
            MonitorMetadata {
                primary: false,
                x: 0,
                y: 200,
                name: Some("Lower".to_string()),
                width: 1920,
                height: 1080,
            },
            MonitorMetadata {
                primary: true,
                x: 0,
                y: 0,
                name: Some("Primary".to_string()),
                width: 2560,
                height: 1440,
            },
            MonitorMetadata {
                primary: false,
                x: 0,
                y: 0,
                name: Some("Left".to_string()),
                width: 1280,
                height: 1024,
            },
        ];

        monitors.sort_by(compare_monitor_metadata);

        let names: Vec<_> = monitors
            .iter()
            .map(|metadata| metadata.name.as_deref().unwrap_or_default())
            .collect();
        assert_eq!(names, ["Primary", "Left", "Lower", "Right"]);
    }

    #[test]
    fn monitor_sources_use_sorted_indices_and_normalized_sizes() {
        let metadata = MonitorMetadata {
            primary: true,
            x: 0,
            y: 0,
            name: Some("Main display".to_string()),
            width: 1920,
            height: 1200,
        };
        let source = monitor_source(0, &metadata);

        assert_eq!(source.source_type, ScreenshotSourceType::Screen);
        assert_eq!(source.id, "screen:0:0");
        assert_eq!(source.name, "Main display");
        assert_eq!(source.size.width, 2304);
        assert_eq!(source.size.height, 1440);
    }

    #[test]
    fn monitor_without_a_name_gets_an_indexed_fallback() {
        let unnamed = MonitorMetadata {
            primary: false,
            x: 0,
            y: 0,
            name: None,
            width: 1280,
            height: 720,
        };

        assert_eq!(
            effective_monitor_name(unnamed.name.as_deref(), 1),
            "Screen 2"
        );
        assert_eq!(
            monitor_source(1, &unnamed).name,
            "Screen 2",
            "fallback names follow the sorted monitor position"
        );
    }

    #[test]
    fn window_sources_use_native_handles_and_fit_dimensions() {
        let source = window_source(4242, "  Example window  ", 800, 600)
            .expect("titled window should produce a source");

        assert_eq!(source.source_type, ScreenshotSourceType::Window);
        assert_eq!(source.id, "window:4242:0");
        assert_eq!(source.name, "Example window");
        assert_eq!(source.size.width, 1920);
        assert_eq!(source.size.height, 1440);
    }

    #[test]
    fn untitled_or_empty_windows_are_skipped() {
        assert_eq!(window_source(1, "", 800, 600), None);
        assert_eq!(window_source(1, "   \t", 800, 600), None);
        assert_eq!(window_source(1, "Example", 0, 600), None);
    }

    #[test]
    fn crop_is_applied_in_normalized_coordinates() {
        let image = normalized_quadrants();
        let crop = Crop {
            x: 1280,
            y: 720,
            width: 640,
            height: 360,
        };

        let cropped = apply_crop(&image, &crop).expect("crop should stay in bounds");

        assert_eq!(cropped.dimensions(), (640, 360));
        for (_, _, color) in cropped.enumerate_pixels() {
            assert_eq!(*color, pixel(255, 255, 0), "bottom-right quadrant crop");
        }
    }

    #[test]
    fn crop_is_applied_after_normalizing_a_larger_capture() {
        let normalized = normalized_quadrants();
        let larger = image::imageops::resize(
            &normalized,
            3840,
            2160,
            image::imageops::FilterType::Triangle,
        );
        let crop = Crop {
            x: 1280,
            y: 720,
            width: 640,
            height: 360,
        };

        let bytes = render_capture(larger, Some(&crop)).expect("capture should render");
        let rendered = decode_png(&bytes);

        assert_eq!(rendered.dimensions(), (640, 360));
        let center = rendered.get_pixel(320, 180);
        assert_eq!(
            *center,
            pixel(255, 255, 0),
            "center of the bottom-right crop"
        );
    }

    #[test]
    fn render_without_crop_returns_the_normalized_png() {
        let image = normalized_quadrants();

        let bytes = render_capture(image, None).expect("capture should render");
        let rendered = decode_png(&bytes);

        assert_eq!(rendered.dimensions(), (TARGET_WIDTH, TARGET_HEIGHT));
        assert_eq!(*rendered.get_pixel(100, 100), pixel(255, 0, 0));
        assert_eq!(*rendered.get_pixel(2500, 100), pixel(0, 255, 0));
        assert_eq!(*rendered.get_pixel(100, 1300), pixel(0, 0, 255));
        assert_eq!(*rendered.get_pixel(2500, 1300), pixel(255, 255, 0));
    }

    #[test]
    fn png_encoding_writes_a_decodable_png_header() {
        let mut image = RgbaImage::new(2, 1);
        image.put_pixel(0, 0, pixel(10, 20, 30));
        image.put_pixel(1, 0, pixel(40, 50, 60));

        let bytes = encode_png(&image).expect("PNG should encode");
        let decoded = decode_png(&bytes);

        assert_eq!(&bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert_eq!(decoded.dimensions(), (2, 1));
        assert_eq!(*decoded.get_pixel(0, 0), pixel(10, 20, 30));
        assert_eq!(*decoded.get_pixel(1, 0), pixel(40, 50, 60));
    }

    #[test]
    fn crop_clamps_negative_origins_and_oversized_edges() {
        let rect = clamp_crop(
            &Crop {
                x: -100,
                y: -50,
                width: 500,
                height: 400,
            },
            300,
            250,
        )
        .expect("overlapping crop should clamp");

        assert_eq!(
            rect,
            PixelRect {
                x: 0,
                y: 0,
                width: 300,
                height: 250,
            }
        );
    }

    #[test]
    fn crop_rejects_non_positive_or_non_overlapping_rectangles() {
        let cases = [
            Crop {
                x: 0,
                y: 0,
                width: 0,
                height: 10,
            },
            Crop {
                x: 0,
                y: 0,
                width: 10,
                height: -1,
            },
            Crop {
                x: 300,
                y: 0,
                width: 10,
                height: 10,
            },
            Crop {
                x: -20,
                y: 0,
                width: 10,
                height: 10,
            },
        ];

        for crop in cases {
            let result = clamp_crop(&crop, 300, 250);
            assert!(result.is_err(), "crop {crop:?} should be rejected");
        }

        let out_of_range = clamp_crop(
            &Crop {
                x: 300,
                y: 0,
                width: 10,
                height: 10,
            },
            300,
            250,
        );
        assert!(
            out_of_range.is_err(),
            "crop past the right edge should fail"
        );
        let full_image = clamp_crop(
            &Crop {
                x: 0,
                y: 0,
                width: i64::MAX,
                height: i64::MAX,
            },
            300,
            250,
        )
        .expect("oversized crop should clamp to the full image");
        assert_eq!(
            full_image,
            PixelRect {
                x: 0,
                y: 0,
                width: 300,
                height: 250,
            }
        );
        let partial_overflow = clamp_crop(
            &Crop {
                x: 200,
                y: 200,
                width: i64::MAX,
                height: i64::MAX,
            },
            300,
            250,
        )
        .expect("oversized crop should clamp to the remaining image");
        assert_eq!(
            partial_overflow,
            PixelRect {
                x: 200,
                y: 200,
                width: 100,
                height: 50,
            }
        );
    }
}
