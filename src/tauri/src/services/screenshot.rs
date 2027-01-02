use std::fmt;
use std::io::Cursor;
use std::sync::Mutex;

use image::{imageops, ImageFormat, RgbaImage};
use serde::Serialize;
use tauri::ipc::Response;
use xcap::{Monitor, Window};

use crate::services::presets::{Crop, ScreenshotOptions, ScreenshotSourceType};

const SCREEN_NOT_FOUND: &str = "No screen found to capture.";
const WINDOW_NOT_FOUND: &str = "No window found to capture.";

/// Stable error categories exposed to the renderer alongside a human message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotErrorCode {
    ScreenUnavailable,
    WindowUnavailable,
    InvalidCrop,
    CaptureFailed,
    EncodeFailed,
    TaskFailed,
}

/// Serialized capture failure returned by screenshot commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotError {
    pub code: ScreenshotErrorCode,
    pub message: String,
}

impl ScreenshotError {
    fn new(code: ScreenshotErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn screen_unavailable() -> Self {
        Self::new(ScreenshotErrorCode::ScreenUnavailable, SCREEN_NOT_FOUND)
    }

    fn window_unavailable() -> Self {
        Self::new(ScreenshotErrorCode::WindowUnavailable, WINDOW_NOT_FOUND)
    }

    fn invalid_crop(message: impl Into<String>) -> Self {
        Self::new(ScreenshotErrorCode::InvalidCrop, message)
    }

    fn capture_failed(message: impl Into<String>) -> Self {
        Self::new(ScreenshotErrorCode::CaptureFailed, message)
    }

    fn encode_failed(message: impl Into<String>) -> Self {
        Self::new(ScreenshotErrorCode::EncodeFailed, message)
    }

    fn task_failed(message: impl Into<String>) -> Self {
        Self::new(ScreenshotErrorCode::TaskFailed, message)
    }
}

impl fmt::Display for ScreenshotError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ScreenshotError {}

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
static CAPTURE_LOCK: Mutex<()> = Mutex::new(());

/// Enumerates monitors and capturable windows in a blocking worker.
pub async fn list_sources() -> Result<Vec<ScreenshotSource>, ScreenshotError> {
    run_blocking(list_sources_blocking).await
}

/// Captures, crops, and PNG-encodes a screenshot for the supplied options.
pub async fn capture_options(options: &ScreenshotOptions) -> Result<Vec<u8>, ScreenshotError> {
    let options = options.clone();
    run_blocking(move || capture_options_blocking(&options)).await
}

async fn run_blocking<T, F>(task: F) -> Result<T, ScreenshotError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, ScreenshotError> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = CAPTURE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        task()
    })
    .await
    .map_err(|error| ScreenshotError::task_failed(format!("screenshot task failed: {error}")))?
}

/// Formats a stable screen identifier from the display device name, falling
/// back to the native xcap monitor id when no name is available. Windows
/// `HMONITOR` values and Linux XRandR ids are session handles and must not be
/// persisted. macOS ids are CGDirectDisplayIDs and remain stable across reuse.
#[must_use]
fn screen_source_id(name: Option<&str>, native_id: u32) -> String {
    #[cfg(target_os = "macos")]
    {
        let _ = name;
        format!("screen:{native_id}")
    }

    #[cfg(not(target_os = "macos"))]
    match name.and_then(trimmed_name) {
        Some(name) => format!("screen:name:{name}"),
        None => format!("screen:{native_id}"),
    }
}

fn screen_source_key(monitor: &Monitor) -> Option<String> {
    let native_id = monitor.id().ok()?;
    Some(screen_source_id(monitor.name().ok().as_deref(), native_id))
}

/// Formats a window identifier from its session-native xcap window id.
#[must_use]
fn window_source_id(native_id: u32) -> String {
    format!("window:{native_id}")
}

#[must_use]
fn window_matches(native_id: u32, requested_id: &str) -> bool {
    window_source_id(native_id) == requested_id
}

fn trimmed_name(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PixelRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

/// Intersects a stored native-pixel crop rectangle with the captured image
/// bounds. Non-positive sizes and rectangles that miss the image are rejected;
/// negative origins and oversized edges are clamped to the image.
fn clamp_crop(
    crop: &Crop,
    image_width: u32,
    image_height: u32,
) -> Result<PixelRect, ScreenshotError> {
    if crop.width <= 0 || crop.height <= 0 {
        return Err(ScreenshotError::invalid_crop(format!(
            "invalid crop rectangle: width and height must be positive ({}x{})",
            crop.width, crop.height
        )));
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
        return Err(ScreenshotError::invalid_crop(format!(
            "crop rectangle ({}, {}, {}x{}) does not intersect the {image_width}x{image_height} captured image",
            crop.x, crop.y, crop.width, crop.height
        )));
    }

    Ok(PixelRect {
        x: left as u32,
        y: top as u32,
        width: width as u32,
        height: height as u32,
    })
}

fn apply_crop(image: &RgbaImage, crop: &Crop) -> Result<RgbaImage, ScreenshotError> {
    let rect = clamp_crop(crop, image.width(), image.height())?;
    Ok(imageops::crop_imm(image, rect.x, rect.y, rect.width, rect.height).to_image())
}

fn encode_png(image: &RgbaImage) -> Result<Vec<u8>, ScreenshotError> {
    let mut cursor = Cursor::new(Vec::new());
    image
        .write_to(&mut cursor, ImageFormat::Png)
        .map_err(|error| {
            ScreenshotError::encode_failed(format!("failed to encode screenshot PNG: {error}"))
        })?;
    Ok(cursor.into_inner())
}

/// Applies an optional crop in native source pixels and encodes the result as
/// PNG bytes without resizing.
fn render_capture(image: RgbaImage, crop: Option<&Crop>) -> Result<Vec<u8>, ScreenshotError> {
    let rendered = match crop {
        Some(crop) => apply_crop(&image, crop)?,
        None => image,
    };
    encode_png(&rendered)
}

fn list_sources_blocking() -> Result<Vec<ScreenshotSource>, ScreenshotError> {
    let mut sources = Vec::new();

    let monitors = Monitor::all().map_err(|error| {
        ScreenshotError::capture_failed(format!("failed to enumerate screens: {error}"))
    })?;
    for (index, monitor) in monitors.iter().enumerate() {
        let Some(id) = screen_source_key(monitor) else {
            continue;
        };
        let Ok(width) = monitor.width() else {
            continue;
        };
        let Ok(height) = monitor.height() else {
            continue;
        };
        if width == 0 || height == 0 {
            continue;
        }
        let name = monitor
            .friendly_name()
            .ok()
            .and_then(|name| trimmed_name(&name))
            .or_else(|| monitor.name().ok().and_then(|name| trimmed_name(&name)))
            .unwrap_or_else(|| format!("Screen {}", index + 1));
        sources.push(ScreenshotSource {
            source_type: ScreenshotSourceType::Screen,
            id,
            name,
            size: SourceSize { width, height },
        });
    }

    let windows = Window::all().map_err(|error| {
        ScreenshotError::capture_failed(format!("failed to enumerate windows: {error}"))
    })?;
    let mut window_sources = Vec::new();
    for window in windows {
        if window.is_minimized().unwrap_or(false) {
            continue;
        }
        let Ok(native_id) = window.id() else {
            continue;
        };
        let Ok(width) = window.width() else {
            continue;
        };
        let Ok(height) = window.height() else {
            continue;
        };
        if width == 0 || height == 0 {
            continue;
        }
        let title = window.title().unwrap_or_default();
        let Some(name) = trimmed_name(&title) else {
            continue;
        };
        window_sources.push(ScreenshotSource {
            source_type: ScreenshotSourceType::Window,
            id: window_source_id(native_id),
            name,
            size: SourceSize { width, height },
        });
    }
    window_sources.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.id.cmp(&right.id))
    });
    log::trace!(
        "enumerated {} screens and {} windows",
        sources.len(),
        window_sources.len()
    );
    sources.extend(window_sources);

    Ok(sources)
}

fn capture_screen(requested_id: &str) -> Result<RgbaImage, ScreenshotError> {
    let monitors = Monitor::all().map_err(|error| {
        ScreenshotError::capture_failed(format!("failed to enumerate screens: {error}"))
    })?;
    let monitor = monitors
        .into_iter()
        .find(|monitor| screen_source_key(monitor).as_deref() == Some(requested_id));
    let Some(monitor) = monitor else {
        return Err(ScreenshotError::screen_unavailable());
    };

    monitor.capture_image().map_err(|error| {
        ScreenshotError::capture_failed(format!("failed to capture screen: {error}"))
    })
}

fn capture_window(requested_id: &str) -> Result<RgbaImage, ScreenshotError> {
    let windows = Window::all().map_err(|error| {
        ScreenshotError::capture_failed(format!("failed to enumerate windows: {error}"))
    })?;
    let window = windows
        .into_iter()
        .filter(|window| !window.is_minimized().unwrap_or(false))
        .find(|window| {
            window
                .id()
                .is_ok_and(|native_id| window_matches(native_id, requested_id))
        });
    let Some(window) = window else {
        return Err(ScreenshotError::window_unavailable());
    };

    window.capture_image().map_err(|error| {
        ScreenshotError::capture_failed(format!("failed to capture window: {error}"))
    })
}

fn capture_options_blocking(options: &ScreenshotOptions) -> Result<Vec<u8>, ScreenshotError> {
    let captured = match options.source_type {
        ScreenshotSourceType::Screen => capture_screen(&options.source_id)?,
        ScreenshotSourceType::Window => capture_window(&options.source_id)?,
    };

    let bytes = render_capture(captured, options.crop.as_ref())?;
    log::trace!(
        "captured {:?} source `{}` with crop {:?}: {} bytes",
        options.source_type,
        options.source_id,
        options.crop,
        bytes.len()
    );
    Ok(bytes)
}

/// Enumerates screens and windows as renderer-facing screenshot sources.
#[tauri::command]
pub async fn get_screenshot_sources() -> Result<Vec<ScreenshotSource>, ScreenshotError> {
    list_sources().await
}

/// Captures a screenshot for the given source/crop options and returns raw PNG
/// bytes. Taking options directly keeps unsaved preview presets independent of
/// persisted preset metadata such as `id`.
#[tauri::command]
pub async fn take_screenshot_with_options(
    options: ScreenshotOptions,
) -> Result<Response, ScreenshotError> {
    let bytes = capture_options(&options).await?;
    Ok(Response::new(bytes))
}

#[cfg(test)]
mod tests {
    use super::{
        clamp_crop, render_capture, screen_source_id, window_matches, PixelRect, ScreenshotError,
        ScreenshotErrorCode,
    };
    use crate::services::presets::Crop;
    use image::{ImageFormat, Rgba, RgbaImage};

    fn pixel(red: u8, green: u8, blue: u8) -> Rgba<u8> {
        Rgba([red, green, blue, 255])
    }

    fn quadrant_image(width: u32, height: u32) -> RgbaImage {
        let mut image = RgbaImage::new(width, height);
        let half_width = width / 2;
        let half_height = height / 2;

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
    fn when_rendering_without_crop_then_native_dimensions_and_pixels_are_preserved() {
        let image = quadrant_image(1024, 768);

        let bytes = render_capture(image, None).expect("capture should render");
        let rendered = decode_png(&bytes);

        assert_eq!(rendered.dimensions(), (1024, 768));
        assert_eq!(*rendered.get_pixel(100, 100), pixel(255, 0, 0));
        assert_eq!(*rendered.get_pixel(900, 700), pixel(255, 255, 0));
    }

    #[test]
    fn when_cropping_then_crop_is_applied_in_native_source_pixels() {
        let image = quadrant_image(640, 360);
        let crop = Crop {
            x: 320,
            y: 180,
            width: 160,
            height: 90,
        };

        let bytes = render_capture(image, Some(&crop)).expect("capture should render");
        let rendered = decode_png(&bytes);

        assert_eq!(rendered.dimensions(), (160, 90));
        assert_eq!(*rendered.get_pixel(0, 0), pixel(255, 255, 0));
        assert_eq!(*rendered.get_pixel(159, 89), pixel(255, 255, 0));
    }

    #[test]
    fn when_crop_exceeds_image_bounds_then_it_is_clamped_to_the_image() {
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

    #[test]
    fn when_crop_size_is_non_positive_then_it_is_rejected() {
        let zero_width = Crop {
            x: 0,
            y: 0,
            width: 0,
            height: 10,
        };
        let negative_height = Crop {
            x: 0,
            y: 0,
            width: 10,
            height: -1,
        };

        let zero_width_error =
            clamp_crop(&zero_width, 300, 250).expect_err("zero width should fail");
        let negative_height_error =
            clamp_crop(&negative_height, 300, 250).expect_err("negative height should fail");

        assert_eq!(zero_width_error.code, ScreenshotErrorCode::InvalidCrop);
        assert!(zero_width_error
            .message
            .contains("width and height must be positive"));
        assert_eq!(negative_height_error.code, ScreenshotErrorCode::InvalidCrop);
        assert!(negative_height_error
            .message
            .contains("width and height must be positive"));
    }

    #[test]
    fn when_crop_does_not_intersect_image_then_it_is_rejected() {
        let past_right_edge = Crop {
            x: 300,
            y: 0,
            width: 10,
            height: 10,
        };
        let before_left_edge = Crop {
            x: -20,
            y: 0,
            width: 10,
            height: 10,
        };

        let past_right_edge_error =
            clamp_crop(&past_right_edge, 300, 250).expect_err("past right edge should fail");
        let before_left_edge_error =
            clamp_crop(&before_left_edge, 300, 250).expect_err("before left edge should fail");

        assert_eq!(past_right_edge_error.code, ScreenshotErrorCode::InvalidCrop);
        assert!(past_right_edge_error.message.contains("does not intersect"));
        assert_eq!(
            before_left_edge_error.code,
            ScreenshotErrorCode::InvalidCrop
        );
        assert!(before_left_edge_error
            .message
            .contains("does not intersect"));
    }

    #[test]
    fn when_serializing_source_errors_then_code_and_message_are_exposed() {
        let screen_error = ScreenshotError::screen_unavailable();
        let window_error = ScreenshotError::window_unavailable();

        assert_eq!(
            serde_json::to_value(&screen_error).expect("error should serialize"),
            serde_json::json!({
                "code": "screen_unavailable",
                "message": "No screen found to capture."
            })
        );
        assert_eq!(
            serde_json::to_value(&window_error).expect("error should serialize"),
            serde_json::json!({
                "code": "window_unavailable",
                "message": "No window found to capture."
            })
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn when_formatting_a_screen_source_then_the_display_name_is_preferred_over_the_native_handle() {
        assert_eq!(
            screen_source_id(Some("\\\\.\\DISPLAY1"), 7),
            "screen:name:\\\\.\\DISPLAY1"
        );
        assert_eq!(screen_source_id(Some("  "), 7), "screen:7");
        assert_eq!(screen_source_id(None, 7), "screen:7");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn when_formatting_a_macos_screen_source_then_the_display_id_is_used() {
        assert_eq!(screen_source_id(Some("Display #1"), 7), "screen:7");
    }

    #[test]
    fn when_matching_window_sources_then_only_exact_native_ids_match() {
        assert!(window_matches(4242, "window:4242"));
        assert!(!window_matches(4242, "window:4242:0"));
        assert!(!window_matches(4242, "screen:4242"));
    }
}
