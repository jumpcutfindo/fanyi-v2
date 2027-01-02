use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_store::Store;
use uuid::Uuid;

use crate::services::keybinds::{KeybindAction, KeybindService};
use crate::services::screenshot_handoff::trigger_preset;
use crate::services::storage::{self, Migration, Stores};

pub const FILE_NAME: &str = "presets.json";
const PRESETS_KEY: &str = "presets";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScreenshotSourceType {
    Screen,
    Window,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crop {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotOptions {
    #[serde(rename = "type")]
    pub source_type: ScreenshotSourceType,
    pub source_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Crop>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CustomPresetType {
    #[default]
    Custom,
}

/// Legacy preset files omit `type` even though the shared TS type declares
/// `type: 'custom'`. Treat it as optional so both legacy files and payloads
/// carrying `type` round-trip without changing shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomScreenshotPreset {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub preset_type: Option<CustomPresetType>,
    pub options: ScreenshotOptions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keybind: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddScreenshotPresetPayload {
    pub name: String,
    pub description: String,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub preset_type: Option<CustomPresetType>,
    pub options: ScreenshotOptions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keybind: Option<String>,
}

fn canonicalize_legacy_keybind(raw: &str) -> String {
    if raw.trim().is_empty() {
        return raw.to_string();
    }
    raw.split('+')
        .map(|token| canonical_legacy_token(token.trim()))
        .collect::<Vec<_>>()
        .join("+")
}

fn canonical_legacy_token(token: &str) -> String {
    let upper = token.to_ascii_uppercase();
    match upper.as_str() {
        "CTRL" | "CONTROL" => "Control".to_string(),
        "SHIFT" => "Shift".to_string(),
        "ALT" | "OPTION" => "Alt".to_string(),
        "META" | "SUPER" | "CMD" | "COMMAND" | "WIN" | "WINDOWS" => "Super".to_string(),
        "COMMANDORCONTROL" | "CMDORCTRL" | "CMDORCONTROL" | "COMMANDORCTRL" => {
            "CommandOrControl".to_string()
        }
        "SPACE" => "Space".to_string(),
        "ENTER" => "Enter".to_string(),
        "TAB" => "Tab".to_string(),
        "ESC" | "ESCAPE" => "Escape".to_string(),
        "BACKSPACE" => "Backspace".to_string(),
        "DELETE" => "Delete".to_string(),
        "INSERT" => "Insert".to_string(),
        "HOME" => "Home".to_string(),
        "END" => "End".to_string(),
        "PAGEUP" => "PageUp".to_string(),
        "PAGEDOWN" => "PageDown".to_string(),
        "ARROWUP" | "UP" => "Up".to_string(),
        "ARROWDOWN" | "DOWN" => "Down".to_string(),
        "ARROWLEFT" | "LEFT" => "Left".to_string(),
        "ARROWRIGHT" | "RIGHT" => "Right".to_string(),
        "CAPSLOCK" => "Capslock".to_string(),
        "NUMLOCK" => "Numlock".to_string(),
        "SCROLLLOCK" => "Scrolllock".to_string(),
        "PRINTSCREEN" => "PrintScreen".to_string(),
        "PAUSE" | "PAUSEBREAK" => "Pause".to_string(),
        _ => upper,
    }
}

fn canonicalize_stored_keybinds(document: &mut serde_json::Map<String, serde_json::Value>) -> bool {
    let Some(presets) = document
        .get_mut(PRESETS_KEY)
        .and_then(serde_json::Value::as_array_mut)
    else {
        return false;
    };

    let mut changed = false;
    for preset in presets {
        let Some(object) = preset.as_object_mut() else {
            continue;
        };
        let Some(serde_json::Value::String(keybind)) = object.get_mut("keybind") else {
            continue;
        };
        let canonical = canonicalize_legacy_keybind(keybind);
        if canonical != *keybind {
            *keybind = canonical;
            changed = true;
        }
    }
    changed
}

/// Validates a presets document and adds `schemaVersion` when
/// it is missing. Legacy renderer-native keybinds are normalized once to the
/// canonical accelerator format used by the renderer and shortcut runtime.
/// Malformed JSON or missing/invalid fields return an error so startup fails
/// without overwriting existing presets.
pub fn migrate(existing: Option<&[u8]>) -> Result<Migration, String> {
    let Some(bytes) = existing else {
        let mut document = serde_json::Map::new();
        storage::stamp_schema_version(&mut document);
        document.insert(PRESETS_KEY.to_string(), serde_json::json!([]));
        return Ok(Migration {
            document,
            needs_save: true,
        });
    };

    let mut document = storage::parse_document(bytes, FILE_NAME)?;
    let has_schema_version = storage::check_schema_version(&document, FILE_NAME)?;

    let raw_presets = document
        .get(PRESETS_KEY)
        .ok_or_else(|| format!("{FILE_NAME}: missing required `{PRESETS_KEY}` array"))?;
    serde_json::from_value::<Vec<CustomScreenshotPreset>>(raw_presets.clone())
        .map_err(|error| format!("{FILE_NAME}: invalid `{PRESETS_KEY}`: {error}"))?;

    let keybinds_changed = canonicalize_stored_keybinds(&mut document);
    let needs_save = !has_schema_version || keybinds_changed;
    if !has_schema_version {
        storage::stamp_schema_version(&mut document);
    }

    Ok(Migration {
        document,
        needs_save,
    })
}

pub fn read_presets(
    store: &Store<impl tauri::Runtime>,
) -> Result<Vec<CustomScreenshotPreset>, String> {
    let value = store
        .get(PRESETS_KEY)
        .ok_or_else(|| format!("presets store is missing `{PRESETS_KEY}`"))?;
    serde_json::from_value(value).map_err(|error| format!("invalid stored presets: {error}"))
}

pub fn write_presets(
    store: &Store<impl tauri::Runtime>,
    presets: &[CustomScreenshotPreset],
) -> Result<(), String> {
    let serialized = serde_json::to_value(presets)
        .map_err(|error| format!("failed to serialize presets: {error}"))?;
    store.set(PRESETS_KEY, serialized);
    store
        .save()
        .map_err(|error| format!("failed to save presets: {error}"))
}

/// Generates a UUID v4 id and appends the new preset.
pub fn add_preset(
    presets: &mut Vec<CustomScreenshotPreset>,
    payload: AddScreenshotPresetPayload,
) -> CustomScreenshotPreset {
    let preset = CustomScreenshotPreset {
        id: Uuid::new_v4().to_string(),
        name: payload.name,
        description: payload.description,
        preset_type: payload.preset_type,
        options: payload.options,
        keybind: payload.keybind,
    };
    presets.push(preset.clone());
    preset
}

/// Replaces a preset by id. Returns the previous preset so callers can roll
/// back a keybind sync if saving the store fails.
pub fn replace_preset(
    presets: &mut [CustomScreenshotPreset],
    preset: CustomScreenshotPreset,
) -> Option<CustomScreenshotPreset> {
    let existing = presets.iter_mut().find(|item| item.id == preset.id)?;
    Some(std::mem::replace(existing, preset))
}

/// Removes a preset by id. Returns the removed preset so callers can
/// unregister or roll back its keybind.
pub fn remove_preset(
    presets: &mut Vec<CustomScreenshotPreset>,
    id: &str,
) -> Option<CustomScreenshotPreset> {
    let index = presets.iter().position(|preset| preset.id == id)?;
    Some(presets.remove(index))
}

#[tauri::command]
pub fn get_screenshot_presets(
    stores: State<'_, Stores>,
) -> Result<Vec<CustomScreenshotPreset>, String> {
    let presets = read_presets(&stores.presets)?;
    log::trace!("loaded {} screenshot presets", presets.len());
    Ok(presets)
}

fn active_keybind(preset: &CustomScreenshotPreset) -> Option<&str> {
    preset
        .keybind
        .as_deref()
        .filter(|keybind| !keybind.trim().is_empty())
}

fn trigger_action(app: &AppHandle, preset: &CustomScreenshotPreset) -> KeybindAction {
    let app = app.clone();
    let preset = preset.clone();
    Arc::new(move || {
        let app = app.clone();
        let preset = preset.clone();
        tauri::async_runtime::spawn(async move {
            log::trace!(
                "preset shortcut fired for `{}` ({})",
                preset.name,
                preset.id
            );
            if let Err(error) = trigger_preset(&app, &preset).await {
                log::error!("failed to trigger preset `{}`: {error}", preset.name);
            }
        });
    })
}

/// Registers the preset's keybind with the generic keybind runtime, if any.
fn register_preset_keybind(
    app: &AppHandle,
    keybinds: &KeybindService,
    preset: &CustomScreenshotPreset,
) -> Result<(), String> {
    let Some(keybind) = active_keybind(preset) else {
        return Ok(());
    };
    keybinds.register(&preset.id, keybind, trigger_action(app, preset))?;
    log::trace!(
        "registered preset keybind `{keybind}` for `{}`",
        preset.name
    );
    Ok(())
}

/// Replaces the preset's registered keybind, removing it when cleared.
fn replace_preset_keybind(
    app: &AppHandle,
    keybinds: &KeybindService,
    preset: &CustomScreenshotPreset,
) -> Result<(), String> {
    let Some(keybind) = active_keybind(preset) else {
        return keybinds.remove(&preset.id);
    };
    keybinds.replace(&preset.id, keybind, trigger_action(app, preset))?;
    log::trace!("updated preset keybind `{keybind}` for `{}`", preset.name);
    Ok(())
}

/// Rolls the runtime back to the previously stored preset binding.
fn rollback_preset_keybind(
    app: &AppHandle,
    keybinds: &KeybindService,
    previous: &CustomScreenshotPreset,
) -> Result<(), String> {
    keybinds.remove(&previous.id)?;
    register_preset_keybind(app, keybinds, previous)
}

#[tauri::command]
pub async fn add_screenshot_preset(
    app: AppHandle,
    stores: State<'_, Stores>,
    keybinds: State<'_, KeybindService>,
    preset: AddScreenshotPresetPayload,
) -> Result<CustomScreenshotPreset, String> {
    let mut presets = read_presets(&stores.presets)?;
    let created = add_preset(&mut presets, preset);
    register_preset_keybind(&app, &keybinds, &created)?;
    if let Err(error) = write_presets(&stores.presets, &presets) {
        if let Err(rollback_error) = keybinds.remove(&created.id) {
            log::error!(
                "failed to roll back keybind for preset `{}`: {rollback_error}",
                created.name
            );
        }
        return Err(error);
    }
    log::trace!(
        "added screenshot preset `{}` ({})",
        created.name,
        created.id
    );
    Ok(created)
}

#[tauri::command]
pub async fn update_screenshot_preset(
    app: AppHandle,
    stores: State<'_, Stores>,
    keybinds: State<'_, KeybindService>,
    preset: CustomScreenshotPreset,
) -> Result<(), String> {
    let mut presets = read_presets(&stores.presets)?;
    if let Some(previous) = replace_preset(&mut presets, preset.clone()) {
        replace_preset_keybind(&app, &keybinds, &preset)?;
        if let Err(error) = write_presets(&stores.presets, &presets) {
            if let Err(rollback_error) = rollback_preset_keybind(&app, &keybinds, &previous) {
                log::error!(
                    "failed to roll back keybind for preset `{}`: {rollback_error}",
                    previous.name
                );
            }
            return Err(error);
        }
        log::trace!(
            "updated screenshot preset `{}` ({})",
            preset.name,
            preset.id
        );
    }
    Ok(())
}

#[tauri::command]
pub async fn delete_screenshot_preset(
    app: AppHandle,
    stores: State<'_, Stores>,
    keybinds: State<'_, KeybindService>,
    id: String,
) -> Result<(), String> {
    let mut presets = read_presets(&stores.presets)?;
    if let Some(removed) = remove_preset(&mut presets, &id) {
        keybinds.remove(&removed.id)?;
        if let Err(error) = write_presets(&stores.presets, &presets) {
            if let Err(rollback_error) = register_preset_keybind(&app, &keybinds, &removed) {
                log::error!(
                    "failed to roll back keybind for preset `{}`: {rollback_error}",
                    removed.name
                );
            }
            return Err(error);
        }
        log::trace!(
            "deleted screenshot preset `{}` ({})",
            removed.name,
            removed.id
        );
    }
    Ok(())
}

/// Registers all stored preset keybinds at startup without aborting startup
/// when one stored keybind is invalid or conflicts.
pub async fn register_preset_keybinds(app: &AppHandle) {
    let presets = {
        let stores = app.state::<Stores>();
        match read_presets(&stores.presets) {
            Ok(presets) => presets,
            Err(error) => {
                log::error!("failed to read presets for keybind registration: {error}");
                return;
            }
        }
    };
    let keybinds = app.state::<KeybindService>();
    log::trace!("registering keybinds for {} presets", presets.len());
    for preset in &presets {
        if let Err(error) = register_preset_keybind(app, &keybinds, preset) {
            log::warn!(
                "failed to register keybind for preset `{}`: {error}",
                preset.name
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        add_preset, migrate, remove_preset, replace_preset, AddScreenshotPresetPayload, Crop,
        CustomPresetType, CustomScreenshotPreset, ScreenshotOptions, ScreenshotSourceType,
        FILE_NAME,
    };
    use crate::services::storage::SCHEMA_VERSION;

    fn build_payload() -> AddScreenshotPresetPayload {
        AddScreenshotPresetPayload {
            name: "Main monitor".to_string(),
            description: "Slides on the primary display".to_string(),
            preset_type: None,
            options: ScreenshotOptions {
                source_type: ScreenshotSourceType::Screen,
                source_id: "screen:0:0".to_string(),
                crop: Some(Crop {
                    x: 120,
                    y: 80,
                    width: 1600,
                    height: 900,
                }),
            },
            keybind: Some("Control+Shift+A".to_string()),
        }
    }

    fn build_email_preset() -> CustomScreenshotPreset {
        CustomScreenshotPreset {
            id: "5d7c1c3e-6a4f-4e1b-9c1d-2f5c8a7b9e01".to_string(),
            name: "Email".to_string(),
            description: "Mail window".to_string(),
            preset_type: Some(CustomPresetType::Custom),
            options: ScreenshotOptions {
                source_type: ScreenshotSourceType::Window,
                source_id: "window:4242".to_string(),
                crop: None,
            },
            keybind: None,
        }
    }

    #[test]
    fn when_migrating_legacy_presets_then_schema_version_and_canonical_keybind_are_added() {
        let legacy_fixture = br#"{
            "presets": [
                {
                    "id": "5d7c1c3e-6a4f-4e1b-9c1d-2f5c8a7b9e01",
                    "name": "Main monitor",
                    "description": "Slides on the primary display",
                    "options": {
                        "type": "screen",
                        "sourceId": "screen:0:0",
                        "crop": { "x": 120, "y": 80, "width": 1600, "height": 900 }
                    },
                    "keybind": "Ctrl + Shift + A"
                }
            ]
        }"#;

        let migration = migrate(Some(legacy_fixture)).expect("fixture should migrate");
        let document = serde_json::Value::Object(migration.document.clone());
        let original: serde_json::Value =
            serde_json::from_slice(legacy_fixture).expect("fixture is JSON");

        let mut expected = original.clone();
        expected["schemaVersion"] = serde_json::json!(SCHEMA_VERSION);
        expected["presets"][0]["keybind"] = serde_json::json!("Control+Shift+A");
        assert!(migration.needs_save);
        assert_eq!(document, expected);
        assert_eq!(
            migration.document.get("schemaVersion"),
            Some(&serde_json::json!(SCHEMA_VERSION))
        );
    }

    #[test]
    fn when_migrating_legacy_keybinds_then_tokens_are_canonicalized() {
        let legacy = br#"{
            "schemaVersion": 1,
            "presets": [
                {
                    "id": "first",
                    "name": "First",
                    "description": "",
                    "options": { "type": "screen", "sourceId": "screen:0" },
                    "keybind": "Meta + Space"
                },
                {
                    "id": "second",
                    "name": "Second",
                    "description": "",
                    "options": { "type": "screen", "sourceId": "screen:0" },
                    "keybind": "Ctrl + Shift + ;"
                }
            ]
        }"#;

        let migration = migrate(Some(legacy)).expect("legacy keybinds should migrate");
        let document = serde_json::Value::Object(migration.document);

        assert!(migration.needs_save);
        assert_eq!(document["presets"][0]["keybind"], "Super+Space");
        assert_eq!(document["presets"][1]["keybind"], "Control+Shift+;");
    }

    #[test]
    fn when_migrating_the_same_presets_twice_then_it_is_idempotent() {
        let original = br#"{"presets":[{"id":"first","name":"First","description":"","options":{"type":"screen","sourceId":"screen:0"},"keybind":"Meta + Space"}]}"#;
        let first = migrate(Some(original)).expect("legacy fixture should migrate");
        let migrated_bytes = serde_json::to_vec(&serde_json::Value::Object(first.document))
            .expect("migrated document should serialize");

        let second = migrate(Some(&migrated_bytes)).expect("migrated fixture should load");

        assert!(!second.needs_save);
        assert_eq!(
            serde_json::Value::Object(second.document),
            serde_json::from_slice::<serde_json::Value>(&migrated_bytes).unwrap()
        );
    }

    #[test]
    fn when_presets_file_is_missing_then_empty_array_is_created() {
        let migration = migrate(None).expect("missing file should use defaults");
        let document = serde_json::Value::Object(migration.document);

        assert!(migration.needs_save);
        assert_eq!(
            document,
            serde_json::json!({ "schemaVersion": SCHEMA_VERSION, "presets": [] })
        );
    }

    #[test]
    fn when_presets_json_is_malformed_then_migration_returns_an_error() {
        let error = migrate(Some(b"[")).expect_err("malformed JSON should fail");

        assert!(error.contains(FILE_NAME));
        assert!(error.contains("malformed JSON"));
    }

    #[test]
    fn when_presets_required_field_is_missing_then_migration_returns_an_error() {
        let error = migrate(Some(br#"{"presets":[{"id":"abc","description":""}]}"#))
            .expect_err("missing fields should fail");

        assert!(error.contains(FILE_NAME));
        assert!(error.contains("name"));
    }

    #[test]
    fn when_presets_array_is_missing_then_migration_returns_an_error() {
        let error = migrate(Some(b"{}")).expect_err("missing presets key should fail");

        assert!(error.contains(FILE_NAME));
        assert!(error.contains("missing required `presets` array"));
    }

    #[test]
    fn when_serializing_a_preset_without_optionals_then_null_fields_are_omitted() {
        let preset = build_email_preset();
        let value = serde_json::to_value(&preset).expect("preset should serialize");

        assert_eq!(value.get("keybind"), None);
        assert_eq!(value["options"].get("crop"), None);
        assert_eq!(value["type"], serde_json::json!("custom"));
    }

    #[test]
    fn when_parsing_a_legacy_preset_without_type_then_it_round_trips_without_type() {
        let legacy_preset = br#"{
            "id": "5d7c1c3e-6a4f-4e1b-9c1d-2f5c8a7b9e01",
            "name": "Main monitor",
            "description": "Slides on the primary display",
            "options": { "type": "screen", "sourceId": "screen:0:0" }
        }"#;
        let parsed: CustomScreenshotPreset =
            serde_json::from_slice(legacy_preset).expect("fixture should parse");
        let serialized = serde_json::to_value(&parsed).expect("preset should serialize");
        let expected: serde_json::Value =
            serde_json::from_slice(legacy_preset).expect("fixture is JSON");

        assert_eq!(serialized, expected);
    }

    #[test]
    fn when_adding_a_preset_then_it_appends_with_a_v4_uuid() {
        let mut presets = vec![build_email_preset()];

        let created = add_preset(&mut presets, build_payload());

        assert_eq!(presets.len(), 2);
        assert_eq!(presets[1], created);
        assert_eq!(
            uuid::Uuid::parse_str(&created.id)
                .expect("generated id should be a UUID")
                .get_version_num(),
            4
        );
    }

    #[test]
    fn when_updating_an_existing_preset_then_it_replaces_only_that_preset() {
        let existing = build_email_preset();
        let mut presets = vec![existing.clone()];
        let mut updated = build_email_preset();
        updated.name = "Updated email".to_string();

        let previous = replace_preset(&mut presets, updated.clone());

        assert_eq!(previous, Some(existing));
        assert_eq!(presets, vec![updated]);
    }

    #[test]
    fn when_updating_a_missing_preset_then_nothing_changes() {
        let original = build_email_preset();
        let mut presets = vec![original.clone()];
        let mut missing = build_email_preset();
        missing.id = "missing-id".to_string();

        let previous = replace_preset(&mut presets, missing);

        assert_eq!(previous, None);
        assert_eq!(presets, vec![original]);
    }

    #[test]
    fn when_deleting_an_existing_preset_then_only_that_preset_is_removed() {
        let first = build_email_preset();
        let mut second = build_email_preset();
        second.id = "second-id".to_string();
        let mut presets = vec![first.clone(), second.clone()];

        let removed = remove_preset(&mut presets, &second.id);

        assert_eq!(removed, Some(second));
        assert_eq!(presets, vec![first]);
    }

    #[test]
    fn when_deleting_a_missing_preset_then_presets_are_unchanged() {
        let original = build_email_preset();
        let mut presets = vec![original.clone()];

        let removed = remove_preset(&mut presets, "missing-id");

        assert_eq!(removed, None);
        assert_eq!(presets, vec![original]);
    }
}
