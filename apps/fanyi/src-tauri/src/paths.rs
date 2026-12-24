use std::path::PathBuf;

use tauri::{AppHandle, Manager, Runtime};

/// Electron dev builds keep their user data in `<appData>/fanyi-dev` so they
/// never touch production data. Tauri dev runs use the same sibling directory.
const DEV_DATA_DIR_NAME: &str = "fanyi-dev";

/// Root directory for mutable app data.
///
/// Production keeps Tauri's `app_data_dir()` (`%APPDATA%/fanyi` on Windows),
/// which matches Electron's `userData` path. Dev runs use
/// `<data_dir>/fanyi-dev`, matching Electron's dev isolation.
pub fn app_data_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    if tauri::is_dev() {
        let data_dir = app
            .path()
            .data_dir()
            .map_err(|error| format!("failed to resolve the OS data directory: {error}"))?;
        Ok(data_dir.join(DEV_DATA_DIR_NAME))
    } else {
        app.path()
            .app_data_dir()
            .map_err(|error| format!("failed to resolve the app data directory: {error}"))
    }
}

/// Absolute store path under the isolated app data directory.
pub fn store_path<R: Runtime>(app: &AppHandle<R>, filename: &str) -> Result<PathBuf, String> {
    Ok(app_data_dir(app)?.join(filename))
}
