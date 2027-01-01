use tauri::{AppHandle, Manager};

/// Applies the persisted theme to the main window so native chrome follows the
/// preference. Called at startup and after `set_preference`.
pub fn apply_theme(app: &AppHandle, is_dark_mode: bool) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window was not found while applying the theme".to_string())?;
    let theme = if is_dark_mode {
        tauri::Theme::Dark
    } else {
        tauri::Theme::Light
    };
    window
        .set_theme(Some(theme))
        .map_err(|error| format!("failed to apply the window theme: {error}"))
}
