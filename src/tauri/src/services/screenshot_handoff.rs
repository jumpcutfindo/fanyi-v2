//! Short-lived handoff of hotkey-triggered screenshots from Rust to the
//! renderer: capture, store PNG bytes under a consume-once token, emit
//! `{ presetId, token }` as JSON, and serve raw bytes through
//! `take_triggered_screenshot`. This is not a processing queue; see
//! `docs/adr/0004-screenshot-handoff.md`.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

use crate::services::presets::CustomScreenshotPreset;
use crate::services::screenshot::capture_options;

pub const TRIGGERED_SCREENSHOT_EVENT: &str = "trigger-screenshot-with-preset";
const TOKEN_TTL: Duration = Duration::from_secs(60);
const MAX_PENDING_SCREENSHOTS: usize = 16;
const MISSING_TOKEN: &str =
    "triggered screenshot was not found or expired; trigger the preset again";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TriggerScreenshotPayload {
    pub preset_id: String,
    pub token: String,
}

#[derive(Debug)]
struct PendingScreenshot {
    png: Vec<u8>,
    created_at: Instant,
}

/// Short-lived, consume-once handoff for screenshots captured by a hotkey.
#[derive(Debug, Default)]
pub struct TriggeredScreenshots {
    pending: Mutex<HashMap<String, PendingScreenshot>>,
}

impl TriggeredScreenshots {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, png: Vec<u8>) -> String {
        let token = Uuid::new_v4().to_string();
        let now = Instant::now();
        let mut pending = self
            .pending
            .lock()
            .expect("triggered screenshot lock poisoned");
        pending.retain(|_, screenshot| {
            now.saturating_duration_since(screenshot.created_at) < TOKEN_TTL
        });
        while pending.len() >= MAX_PENDING_SCREENSHOTS {
            let Some(oldest) = pending
                .iter()
                .min_by_key(|(token, screenshot)| (screenshot.created_at, *token))
                .map(|(token, _)| token.clone())
            else {
                break;
            };
            pending.remove(&oldest);
        }
        log::trace!(
            "stored triggered screenshot ({} bytes, {} pending)",
            png.len(),
            pending.len() + 1
        );
        pending.insert(
            token.clone(),
            PendingScreenshot {
                png,
                created_at: now,
            },
        );
        token
    }

    pub fn take(&self, token: &str) -> Result<Vec<u8>, String> {
        let now = Instant::now();
        let mut pending = self
            .pending
            .lock()
            .expect("triggered screenshot lock poisoned");
        let screenshot = pending
            .remove(token)
            .ok_or_else(|| MISSING_TOKEN.to_string())?;
        if now.saturating_duration_since(screenshot.created_at) > TOKEN_TTL {
            return Err(MISSING_TOKEN.to_string());
        }
        log::trace!(
            "consumed triggered screenshot ({} bytes)",
            screenshot.png.len()
        );
        Ok(screenshot.png)
    }
}

/// Captures a screenshot for a preset snapshot and emits its token to the UI.
pub async fn trigger_preset(
    app: &AppHandle,
    preset: &CustomScreenshotPreset,
) -> Result<(), String> {
    log::trace!(
        "capturing preset `{}` ({}) for hotkey trigger",
        preset.name,
        preset.id
    );
    let png = capture_options(&preset.options)
        .await
        .map_err(|error| error.to_string())?;
    let token = app.state::<TriggeredScreenshots>().insert(png);
    let payload = TriggerScreenshotPayload {
        preset_id: preset.id.clone(),
        token,
    };
    app.emit(TRIGGERED_SCREENSHOT_EVENT, payload)
        .map_err(|error| format!("failed to emit {TRIGGERED_SCREENSHOT_EVENT}: {error}"))
}

/// Returns raw PNG bytes for a token and consumes it.
#[tauri::command]
pub fn take_triggered_screenshot(
    screenshots: State<'_, TriggeredScreenshots>,
    token: String,
) -> Result<Response, String> {
    let png = screenshots.take(&token)?;
    Ok(Response::new(png))
}

#[cfg(test)]
mod tests {
    use super::{TriggeredScreenshots, MISSING_TOKEN};

    #[test]
    fn when_taking_a_triggered_screenshot_then_its_token_is_consumed_once() {
        let screenshots = TriggeredScreenshots::new();
        let png = vec![0x89, b'P', b'N', b'G'];
        let token = screenshots.insert(png.clone());

        assert_eq!(screenshots.take(&token), Ok(png));
        assert_eq!(screenshots.take(&token), Err(MISSING_TOKEN.to_string()));
    }

    #[test]
    fn when_taking_an_unknown_token_then_it_is_rejected() {
        let screenshots = TriggeredScreenshots::new();

        assert_eq!(
            screenshots.take("unknown-token"),
            Err(MISSING_TOKEN.to_string())
        );
    }
}
