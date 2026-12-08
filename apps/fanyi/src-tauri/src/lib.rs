use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::Emitter;

static OCR_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UserPreferences {
    is_dark_mode: bool,
    is_wrap_tabs: bool,
}

fn default_preferences() -> UserPreferences {
    UserPreferences {
        is_dark_mode: false,
        is_wrap_tabs: false,
    }
}

fn initial_ocr_status() -> &'static str {
    "startup"
}

fn startup_ocr_event_status() -> &'static str {
    "unavailable"
}

fn current_ocr_status(unavailable: bool) -> &'static str {
    if unavailable {
        startup_ocr_event_status()
    } else {
        initial_ocr_status()
    }
}

#[tauri::command]
fn get_app_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
fn get_system_os() -> &'static str {
    std::env::consts::OS
}

#[tauri::command]
fn get_preferences() -> UserPreferences {
    default_preferences()
}

#[tauri::command]
fn set_preference(key: String, value: serde_json::Value) {
    // Preferences are not persisted yet; log the request until S2-3 owns it.
    eprintln!("[preferences] set {key} = {value}");
}

#[tauri::command]
fn get_screenshot_presets() -> Vec<serde_json::Value> {
    Vec::new()
}

#[tauri::command]
fn get_ocr_status() -> &'static str {
    current_ocr_status(OCR_UNAVAILABLE.load(Ordering::Relaxed))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_app_version,
            get_system_os,
            get_preferences,
            set_preference,
            get_screenshot_presets,
            get_ocr_status
        ])
        .setup(|app| {
            let handle = app.handle().clone();

            // Exercise the renderer event bridge once, without claiming OCR is
            // ready. Flip the stub status so later `get_ocr_status` calls and
            // refetches stay consistent with the event. S2-6 replaces this
            // with the real supervisor status.
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1500));
                OCR_UNAVAILABLE.store(true, Ordering::Relaxed);
                let _ = handle.emit("ocr-status-changed", startup_ocr_event_status());
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::{
        current_ocr_status, default_preferences, initial_ocr_status, startup_ocr_event_status,
        UserPreferences,
    };

    #[test]
    fn preferences_start_with_expected_defaults() {
        let preferences: UserPreferences = default_preferences();

        assert!(!preferences.is_dark_mode);
        assert!(!preferences.is_wrap_tabs);
    }

    #[test]
    fn ocr_statuses_match_the_renderer_contract() {
        assert_eq!(initial_ocr_status(), "startup");
        assert_eq!(startup_ocr_event_status(), "unavailable");
        assert_eq!(current_ocr_status(false), "startup");
        assert_eq!(current_ocr_status(true), "unavailable");
    }
}
