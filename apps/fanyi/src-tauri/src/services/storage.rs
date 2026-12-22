use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;

use serde_json::{json, Map, Value};
use tauri::{AppHandle, Wry};
use tauri_plugin_store::{Store, StoreBuilder};

use crate::paths;
use crate::services::preferences;
use crate::services::presets;

/// Schema version written to both Electron-compatible JSON stores. Bump when a
/// persisted shape changes and add a migration for older versions.
pub const SCHEMA_VERSION: u64 = 1;
pub const SCHEMA_VERSION_KEY: &str = "schemaVersion";

/// Stores initialized in Tauri's setup hook before commands can run.
pub struct Stores {
    pub preferences: Arc<Store<Wry>>,
    pub presets: Arc<Store<Wry>>,
}

/// Pure migration/validation result for a store file. `document` is the full
/// top-level map so unknown keys survive the migration.
#[derive(Debug)]
pub struct Migration {
    pub document: Map<String, Value>,
    pub needs_save: bool,
}

pub fn init(app: &AppHandle) -> Result<Stores, String> {
    let preferences_path = paths::store_path(app, preferences::FILE_NAME)?;
    let presets_path = paths::store_path(app, presets::FILE_NAME)?;
    let preferences_existing = read_optional(&preferences_path)?;
    let presets_existing = read_optional(&presets_path)?;

    // Validate both files before building either store so a corrupt file never
    // lets the other store be modified during a failed startup.
    let preferences_migration = preferences::migrate(preferences_existing.as_deref())
        .map_err(|error| format!("{}: {error}", preferences_path.display()))?;
    let presets_migration = presets::migrate(presets_existing.as_deref())
        .map_err(|error| format!("{}: {error}", presets_path.display()))?;

    let preferences = build_store(app, &preferences_path, preferences_migration)?;
    let presets = build_store(app, &presets_path, presets_migration)?;

    Ok(Stores {
        preferences,
        presets,
    })
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("failed to read {}: {error}", path.display())),
    }
}

fn build_store(
    app: &AppHandle,
    path: &Path,
    migration: Migration,
) -> Result<Arc<Store<Wry>>, String> {
    let store = StoreBuilder::new(app, path)
        .disable_auto_save()
        .build()
        .map_err(|error| format!("failed to initialize store {}: {error}", path.display()))?;

    if migration.needs_save {
        for (key, value) in migration.document {
            store.set(key, value);
        }
        store
            .save()
            .map_err(|error| format!("failed to save store {}: {error}", path.display()))?;
    }

    Ok(store)
}

pub fn parse_document(bytes: &[u8], file_label: &str) -> Result<Map<String, Value>, String> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("{file_label}: malformed JSON: {error}"))?;

    match value {
        Value::Object(document) => Ok(document),
        _ => Err(format!(
            "{file_label}: expected a JSON object at the top level"
        )),
    }
}

/// Returns whether a supported `schemaVersion` is already present.
pub fn check_schema_version(
    document: &Map<String, Value>,
    file_label: &str,
) -> Result<bool, String> {
    let Some(raw) = document.get(SCHEMA_VERSION_KEY) else {
        return Ok(false);
    };

    let Some(version) = raw.as_u64() else {
        return Err(format!(
            "{file_label}: `{SCHEMA_VERSION_KEY}` must be a non-negative integer"
        ));
    };

    if version != SCHEMA_VERSION {
        return Err(format!(
            "{file_label}: unsupported `{SCHEMA_VERSION_KEY}` {version}; expected {SCHEMA_VERSION}"
        ));
    }

    Ok(true)
}

pub fn stamp_schema_version(document: &mut Map<String, Value>) {
    document.insert(SCHEMA_VERSION_KEY.to_string(), json!(SCHEMA_VERSION));
}
