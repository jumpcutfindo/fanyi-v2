use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_store::Store;

use crate::services::storage::{self, Migration, Stores};

pub const FILE_NAME: &str = "preferences.json";
const PREFERENCES_KEY: &str = "preferences";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct UserPreferences {
    pub is_dark_mode: bool,
    pub is_wrap_tabs: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreferenceKey {
    IsDarkMode,
    IsWrapTabs,
}

impl PreferenceKey {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "isDarkMode" => Ok(Self::IsDarkMode),
            "isWrapTabs" => Ok(Self::IsWrapTabs),
            other => Err(format!(
                "unknown preference key `{other}`: expected `isDarkMode` or `isWrapTabs`"
            )),
        }
    }
}

impl UserPreferences {
    pub fn set(&mut self, key: PreferenceKey, value: bool) {
        match key {
            PreferenceKey::IsDarkMode => self.is_dark_mode = value,
            PreferenceKey::IsWrapTabs => self.is_wrap_tabs = value,
        }
    }
}

/// Validates an Electron/Tauri preferences document and adds `schemaVersion`
/// when it is missing. Malformed JSON or missing/invalid fields return an error
/// so the startup path can fail without overwriting the user's file.
pub fn migrate(existing: Option<&[u8]>) -> Result<Migration, String> {
    let Some(bytes) = existing else {
        let mut document = serde_json::Map::new();
        storage::stamp_schema_version(&mut document);
        document.insert(
            PREFERENCES_KEY.to_string(),
            serde_json::to_value(UserPreferences::default())
                .map_err(|error| format!("{FILE_NAME}: failed to serialize defaults: {error}"))?,
        );
        return Ok(Migration {
            document,
            needs_save: true,
        });
    };

    let mut document = storage::parse_document(bytes, FILE_NAME)?;
    let has_schema_version = storage::check_schema_version(&document, FILE_NAME)?;

    let raw_preferences = document
        .get(PREFERENCES_KEY)
        .ok_or_else(|| format!("{FILE_NAME}: missing required `{PREFERENCES_KEY}` object"))?;
    parse_preferences(raw_preferences)
        .map_err(|error| format!("{FILE_NAME}: invalid `{PREFERENCES_KEY}`: {error}"))?;

    let needs_save = !has_schema_version;
    if needs_save {
        storage::stamp_schema_version(&mut document);
    }

    Ok(Migration {
        document,
        needs_save,
    })
}

fn parse_preferences(value: &serde_json::Value) -> Result<UserPreferences, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "expected an object".to_string())?;
    let is_dark_mode = object
        .get("isDarkMode")
        .ok_or_else(|| "missing required boolean `isDarkMode`".to_string())?
        .as_bool()
        .ok_or_else(|| "`isDarkMode` must be a boolean".to_string())?;
    let is_wrap_tabs = object
        .get("isWrapTabs")
        .ok_or_else(|| "missing required boolean `isWrapTabs`".to_string())?
        .as_bool()
        .ok_or_else(|| "`isWrapTabs` must be a boolean".to_string())?;

    Ok(UserPreferences {
        is_dark_mode,
        is_wrap_tabs,
    })
}

pub fn read_preferences(store: &Store<impl tauri::Runtime>) -> Result<UserPreferences, String> {
    let value = store
        .get(PREFERENCES_KEY)
        .ok_or_else(|| format!("preferences store is missing `{PREFERENCES_KEY}`"))?;
    parse_preferences(&value).map_err(|error| format!("invalid stored preferences: {error}"))
}

pub fn write_preference(
    store: &Store<impl tauri::Runtime>,
    key: PreferenceKey,
    value: bool,
) -> Result<UserPreferences, String> {
    let mut preferences = read_preferences(store)?;
    preferences.set(key, value);

    let serialized = serde_json::to_value(&preferences)
        .map_err(|error| format!("failed to serialize preferences: {error}"))?;
    store.set(PREFERENCES_KEY, serialized);
    store
        .save()
        .map_err(|error| format!("failed to save preferences: {error}"))?;

    Ok(preferences)
}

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

#[tauri::command]
pub fn get_preferences(stores: State<'_, Stores>) -> Result<UserPreferences, String> {
    read_preferences(&stores.preferences)
}

#[tauri::command]
pub fn set_preference(
    app: AppHandle,
    stores: State<'_, Stores>,
    key: String,
    value: bool,
) -> Result<(), String> {
    let key = PreferenceKey::parse(&key)?;
    let preferences = write_preference(&stores.preferences, key, value)?;
    apply_theme(&app, preferences.is_dark_mode)
}

#[cfg(test)]
mod tests {
    use super::{migrate, PreferenceKey, UserPreferences, FILE_NAME};
    use crate::services::storage::SCHEMA_VERSION;

    #[test]
    fn when_migrating_electron_preferences_then_schema_version_is_added_and_data_preserved() {
        let electron_fixture = br#"{"preferences":{"isDarkMode":true,"isWrapTabs":false}}"#;

        let migration = migrate(Some(electron_fixture)).expect("fixture should migrate");
        let document = serde_json::Value::Object(migration.document);

        let expected = serde_json::json!({
            "schemaVersion": SCHEMA_VERSION,
            "preferences": { "isDarkMode": true, "isWrapTabs": false }
        });
        assert!(migration.needs_save);
        assert_eq!(document, expected);
        assert_eq!(
            serde_json::from_value::<UserPreferences>(expected["preferences"].clone()).unwrap(),
            UserPreferences {
                is_dark_mode: true,
                is_wrap_tabs: false,
            }
        );
    }

    #[test]
    fn when_migrating_the_same_preferences_twice_then_it_is_idempotent() {
        let first = migrate(Some(
            br#"{"preferences":{"isDarkMode":false,"isWrapTabs":true}}"#,
        ))
        .expect("electron fixture should migrate");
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
    fn when_preferences_file_is_missing_then_defaults_are_created() {
        let migration = migrate(None).expect("missing file should use defaults");
        let document = serde_json::Value::Object(migration.document);

        assert!(migration.needs_save);
        assert_eq!(
            document,
            serde_json::json!({
                "schemaVersion": SCHEMA_VERSION,
                "preferences": { "isDarkMode": false, "isWrapTabs": false }
            })
        );
    }

    #[test]
    fn when_preferences_json_is_malformed_then_migration_returns_an_error() {
        let error = migrate(Some(b"{not json")).expect_err("malformed JSON should fail");

        assert!(error.contains(FILE_NAME));
        assert!(error.contains("malformed JSON"));
    }

    #[test]
    fn when_preferences_required_field_is_missing_then_migration_returns_an_error() {
        let error = migrate(Some(br#"{"preferences":{"isDarkMode":true}}"#))
            .expect_err("missing field should fail");

        assert!(error.contains(FILE_NAME));
        assert!(error.contains("isWrapTabs"));
    }

    #[test]
    fn when_preferences_field_has_wrong_type_then_migration_returns_an_error() {
        let error = migrate(Some(
            br#"{"preferences":{"isDarkMode":"yes","isWrapTabs":false}}"#,
        ))
        .expect_err("wrong type should fail");

        assert!(error.contains(FILE_NAME));
        assert!(error.contains("isDarkMode"));
    }

    #[test]
    fn when_schema_version_is_unsupported_then_migration_returns_an_error() {
        let error = migrate(Some(
            br#"{"schemaVersion":99,"preferences":{"isDarkMode":false,"isWrapTabs":false}}"#,
        ))
        .expect_err("unsupported schema version should fail");

        assert!(error.contains("unsupported"));
        assert!(error.contains("99"));
    }

    #[test]
    fn when_parsing_preference_keys_then_known_keys_map_and_unknown_keys_fail() {
        let dark_mode = PreferenceKey::parse("isDarkMode").expect("known key");
        let wrap_tabs = PreferenceKey::parse("isWrapTabs").expect("known key");
        let invalid = PreferenceKey::parse("theme").expect_err("unknown key should fail");

        assert_eq!(dark_mode, PreferenceKey::IsDarkMode);
        assert_eq!(wrap_tabs, PreferenceKey::IsWrapTabs);
        assert!(invalid.contains("unknown preference key `theme`"));
    }

    #[test]
    fn when_setting_preferences_then_the_matching_field_changes() {
        let mut preferences = UserPreferences::default();

        preferences.set(PreferenceKey::IsDarkMode, true);
        preferences.set(PreferenceKey::IsWrapTabs, true);

        assert_eq!(
            preferences,
            UserPreferences {
                is_dark_mode: true,
                is_wrap_tabs: true,
            }
        );
    }
}
