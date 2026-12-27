use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{Emitter, Manager, RunEvent};
use tauri_plugin_opener::OpenerExt;
use url::Url;

mod paths;
mod services;
mod theme;

static OCR_UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// Ensures the asynchronous quit cleanup starts at most once.
#[derive(Debug, Default)]
struct ExitGuard {
    started: AtomicBool,
}

impl ExitGuard {
    /// Returns `true` only for the first exit request.
    fn try_begin(&self) -> bool {
        self.started
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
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

/// Accepts only absolute `http` and `https` URLs; everything else is rejected
/// before it reaches the OS opener.
fn validate_external_url(url: &str) -> Result<(), String> {
    let parsed = Url::parse(url).map_err(|error| format!("invalid external URL: {error}"))?;

    match parsed.scheme() {
        "http" | "https" => Ok(()),
        scheme => Err(format!("unsupported URL scheme `{scheme}`")),
    }
}

#[tauri::command]
fn open_external_link(app: tauri::AppHandle, url: String) -> Result<(), String> {
    validate_external_url(&url)?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|error| format!("failed to open external URL: {error}"))
}

#[tauri::command]
fn get_ocr_status() -> &'static str {
    current_ocr_status(OCR_UNAVAILABLE.load(Ordering::Relaxed))
}

/// Shutdown seam for services that must finish before the process exits.
///
/// S2-6 joins the OCR supervisor shutdown here; until then the quit path is
/// exercised without faking service cleanup.
async fn cleanup_before_exit() {}

/// Reports startup failures (for example a corrupt store file) and exits
/// without Tauri's setup panic and without overwriting user data.
fn exit_on_startup_error(error: impl std::fmt::Display) -> ! {
    eprintln!("failed to start Fanyi: {error}");
    std::process::exit(1);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let exit_guard = ExitGuard::default();

    let app = tauri::Builder::default()
        // Must be registered before every other plugin so a second instance is
        // detected before the rest of the app's plugins run.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                if window.is_minimized().unwrap_or(false) {
                    let _ = window.unminimize();
                }
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(services::keybinds::handle_shortcut_event)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            get_app_version,
            get_system_os,
            open_external_link,
            get_ocr_status,
            services::preferences::get_preferences,
            services::preferences::set_preference,
            services::presets::get_screenshot_presets,
            services::presets::add_screenshot_preset,
            services::presets::update_screenshot_preset,
            services::presets::delete_screenshot_preset,
            services::screenshot::get_screenshot_sources,
            services::screenshot::take_screenshot_with_preset,
            services::keybinds::get_used_keybinds,
            services::keybinds::enable_keybinds,
            services::keybinds::disable_keybinds,
            services::screenshot_handoff::take_triggered_screenshot
        ])
        .setup(|app| {
            let stores = match services::init_stores(app.handle()) {
                Ok(stores) => stores,
                Err(error) => exit_on_startup_error(error),
            };
            app.manage(stores);
            app.manage(services::keybinds::KeybindService::new(
                app.handle().clone(),
            ));
            app.manage(services::screenshot_handoff::TriggeredScreenshots::new());

            let preferences = {
                let stores = app.state::<services::Stores>();
                match services::preferences::read_preferences(&stores.preferences) {
                    Ok(preferences) => preferences,
                    Err(error) => exit_on_startup_error(error),
                }
            };
            if let Err(error) = theme::apply_theme(app.handle(), preferences.is_dark_mode) {
                exit_on_startup_error(error);
            }

            let keybind_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                services::presets::register_preset_keybinds(&keybind_handle).await;
            });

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
        .build(tauri::generate_context!());

    let app = match app {
        Ok(app) => app,
        Err(error) => exit_on_startup_error(error),
    };

    app.run(move |app, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            if exit_guard.try_begin() {
                // Defer the exit until async cleanup has run. The exit requested
                // after cleanup sees the guard and proceeds normally.
                api.prevent_exit();

                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    cleanup_before_exit().await;
                    handle.exit(0);
                });
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{
        current_ocr_status, initial_ocr_status, startup_ocr_event_status, validate_external_url,
        ExitGuard,
    };

    #[test]
    fn exit_guard_allows_cleanup_to_start_only_once() {
        let guard = ExitGuard::default();

        let first_request = guard.try_begin();
        let second_request = guard.try_begin();

        assert!(first_request);
        assert!(!second_request);
    }

    #[test]
    fn external_url_validation_accepts_http_and_https() {
        let https_url = "https://example.com/path?q=1";
        let http_url = "http://example.com";

        let https_result = validate_external_url(https_url);
        let http_result = validate_external_url(http_url);

        assert_eq!(https_result, Ok(()));
        assert_eq!(http_result, Ok(()));
    }

    #[test]
    fn external_url_validation_rejects_other_schemes() {
        let file_url = "file:///C:/Windows/System32/cmd.exe";
        let script_url = "javascript:alert(1)";

        let file_error = validate_external_url(file_url).expect_err("file URL should be rejected");
        let script_error =
            validate_external_url(script_url).expect_err("javascript URL should be rejected");

        assert_eq!(file_error, "unsupported URL scheme `file`");
        assert_eq!(script_error, "unsupported URL scheme `javascript`");
    }

    #[test]
    fn external_url_validation_rejects_malformed_and_hostless_urls() {
        let malformed = "not a url";
        let hostless = "http://";

        let malformed_error =
            validate_external_url(malformed).expect_err("malformed URL should be rejected");
        let hostless_error =
            validate_external_url(hostless).expect_err("hostless URL should be rejected");

        assert!(malformed_error.starts_with("invalid external URL"));
        assert!(hostless_error.starts_with("invalid external URL"));
    }

    #[test]
    fn ocr_statuses_match_the_renderer_contract() {
        assert_eq!(initial_ocr_status(), "startup");
        assert_eq!(startup_ocr_event_status(), "unavailable");
        assert_eq!(current_ocr_status(false), "startup");
        assert_eq!(current_ocr_status(true), "unavailable");
    }
}
