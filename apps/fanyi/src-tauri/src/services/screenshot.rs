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

    /// Captures, crops, and PNG-encodes a screenshot for a preset.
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

/// Formats an xcap-native source identifier (`screen:<id>` or `window:<id>`).
#[must_use]
fn source_id(source_type: ScreenshotSourceType, native_id: u32) -> String {
    let prefix = match source_type {
        ScreenshotSourceType::Screen => "screen",
        ScreenshotSourceType::Window => "window",
    };
    format!("{prefix}:{native_id}")
}

/// Matches an exact xcap-native identifier; legacy or suffixed forms do not match.
#[must_use]
fn source_matches(source_type: ScreenshotSourceType, native_id: u32, requested_id: &str) -> bool {
    source_id(source_type, native_id) == requested_id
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

/// Applies an optional crop in native source pixels and encodes the result as
/// PNG bytes without resizing.
fn render_capture(image: RgbaImage, crop: Option<&Crop>) -> Result<Vec<u8>, String> {
    let rendered = match crop {
        Some(crop) => apply_crop(&image, crop)?,
        None => image,
    };
    encode_png(&rendered)
}

fn list_sources_blocking() -> Result<Vec<ScreenshotSource>, String> {
    let mut sources = Vec::new();

    let monitors =
        Monitor::all().map_err(|error| format!("failed to enumerate screens: {error}"))?;
    for (index, monitor) in monitors.iter().enumerate() {
        let Ok(native_id) = monitor.id() else {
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
            id: source_id(ScreenshotSourceType::Screen, native_id),
            name,
            size: SourceSize { width, height },
        });
    }

    let windows = Window::all().map_err(|error| format!("failed to enumerate windows: {error}"))?;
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
            id: source_id(ScreenshotSourceType::Window, native_id),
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
    sources.extend(window_sources);

    Ok(sources)
}

fn capture_screen(requested_id: &str) -> Result<RgbaImage, String> {
    let monitors =
        Monitor::all().map_err(|error| format!("failed to enumerate screens: {error}"))?;
    let monitor = monitors.into_iter().find(|monitor| {
        monitor.id().is_ok_and(|native_id| {
            source_matches(ScreenshotSourceType::Screen, native_id, requested_id)
        })
    });
    let Some(monitor) = monitor else {
        return Err(SCREEN_NOT_FOUND.to_string());
    };

    monitor
        .capture_image()
        .map_err(|error| format!("failed to capture screen: {error}"))
}

fn capture_window(requested_id: &str) -> Result<RgbaImage, String> {
    let windows = Window::all().map_err(|error| format!("failed to enumerate windows: {error}"))?;
    let window = windows
        .into_iter()
        .filter(|window| !window.is_minimized().unwrap_or(false))
        .find(|window| {
            window.id().is_ok_and(|native_id| {
                source_matches(ScreenshotSourceType::Window, native_id, requested_id)
            })
        });
    let Some(window) = window else {
        return Err(WINDOW_NOT_FOUND.to_string());
    };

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
    use super::{clamp_crop, encode_png, render_capture, source_id, source_matches, PixelRect};
    use crate::services::presets::{Crop, ScreenshotSourceType};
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
    fn render_without_crop_preserves_native_dimensions_and_pixels() {
        let image = quadrant_image(1024, 768);

        let bytes = render_capture(image, None).expect("capture should render");
        let rendered = decode_png(&bytes);

        assert_eq!(rendered.dimensions(), (1024, 768));
        assert_eq!(*rendered.get_pixel(100, 100), pixel(255, 0, 0));
        assert_eq!(*rendered.get_pixel(900, 100), pixel(0, 255, 0));
        assert_eq!(*rendered.get_pixel(100, 700), pixel(0, 0, 255));
        assert_eq!(*rendered.get_pixel(900, 700), pixel(255, 255, 0));
    }

    #[test]
    fn render_does_not_upscale_small_captures() {
        let image = quadrant_image(320, 200);

        let bytes = render_capture(image, None).expect("capture should render");
        let rendered = decode_png(&bytes);

        assert_eq!(rendered.dimensions(), (320, 200));
    }

    #[test]
    fn crop_is_applied_in_native_source_pixels() {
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
        for (_, _, color) in rendered.enumerate_pixels() {
            assert_eq!(*color, pixel(255, 255, 0), "bottom-right quadrant crop");
        }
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
    }

    #[test]
    fn source_ids_use_xcap_native_identifiers() {
        assert_eq!(source_id(ScreenshotSourceType::Screen, 7), "screen:7");
        assert_eq!(source_id(ScreenshotSourceType::Window, 4242), "window:4242");
    }

    #[test]
    fn source_matching_is_exact_without_legacy_suffixes_or_fallback() {
        assert!(source_matches(ScreenshotSourceType::Screen, 7, "screen:7"));
        assert!(source_matches(
            ScreenshotSourceType::Window,
            4242,
            "window:4242"
        ));

        for requested in ["screen:7:0", "window:4242:0", "screen:07", ""] {
            assert!(
                !source_matches(ScreenshotSourceType::Screen, 7, requested)
                    && !source_matches(ScreenshotSourceType::Window, 4242, requested),
                "legacy or malformed id {requested:?} should not resolve"
            );
        }
        assert!(!source_matches(ScreenshotSourceType::Screen, 7, "screen:8"));
        assert!(!source_matches(
            ScreenshotSourceType::Window,
            4242,
            "window:4243"
        ));
        assert!(!source_matches(ScreenshotSourceType::Screen, 7, "window:7"));
        assert!(!source_matches(
            ScreenshotSourceType::Window,
            4242,
            "screen:4242"
        ));
    }
}
