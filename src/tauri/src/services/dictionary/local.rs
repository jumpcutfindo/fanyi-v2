//! Local dictionary files stored as per-dictionary JSON under
//! `<app_data_dir>/dictionaries/<id>.json`.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use super::DEFAULT_DICTIONARY_ID;

/// Raw entry persisted in a local dictionary file. Definitions are slash
/// delimited, matching the CEDICT entry shape used across dictionaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RawDictionaryEntry {
    pub(super) id: String,
    pub(super) simplified: String,
    pub(super) traditional: String,
    pub(super) pinyin: String,
    pub(super) definitions: String,
}

/// On-disk shape of a local dictionary. Dates are ISO 8601 RFC 3339 strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LocalDictionaryFile {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) raw_entries: Vec<RawDictionaryEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) url: Option<String>,
    pub(super) created_on: String,
    pub(super) modified_on: String,
}

pub(super) fn validate_dictionary_id(id: &str) -> Result<(), String> {
    if id.trim().is_empty() {
        return Err("dictionary id must not be empty".to_string());
    }
    if id == DEFAULT_DICTIONARY_ID {
        return Err(format!(
            "dictionary id `{DEFAULT_DICTIONARY_ID}` is reserved"
        ));
    }
    if id == "." || id == ".." || id.contains(['/', '\\', '\0']) {
        return Err(format!(
            "dictionary id `{id}` contains invalid path characters"
        ));
    }
    Ok(())
}

pub(super) fn validate_dictionary_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("dictionary name must not be empty".to_string());
    }
    Ok(())
}

pub(super) fn dictionary_file_path(directory: &Path, id: &str) -> PathBuf {
    directory.join(format!("{id}.json"))
}

/// Reads and validates one local dictionary file.
pub(super) fn parse_local_dictionary_file(path: &Path) -> Result<LocalDictionaryFile, String> {
    let text = fs::read_to_string(path).map_err(|error| {
        format!(
            "failed to read local dictionary {}: {error}",
            path.display()
        )
    })?;
    let dictionary: LocalDictionaryFile = serde_json::from_str(&text).map_err(|error| {
        format!(
            "invalid local dictionary JSON in {}: {error}",
            path.display()
        )
    })?;
    validate_local_dictionary_file(path, &dictionary)?;
    Ok(dictionary)
}

fn validate_local_dictionary_file(
    path: &Path,
    dictionary: &LocalDictionaryFile,
) -> Result<(), String> {
    validate_dictionary_id(&dictionary.id)
        .map_err(|error| format!("invalid local dictionary {}: {error}", path.display()))?;
    validate_dictionary_name(&dictionary.name)
        .map_err(|error| format!("invalid local dictionary {}: {error}", path.display()))?;
    validate_iso8601_field(path, "createdOn", &dictionary.created_on)?;
    validate_iso8601_field(path, "modifiedOn", &dictionary.modified_on)?;
    for entry in &dictionary.raw_entries {
        if entry.simplified.trim().is_empty() {
            return Err(format!(
                "invalid local dictionary {}: entry `{}` has no simplified word",
                path.display(),
                entry.id
            ));
        }
    }
    Ok(())
}

fn validate_iso8601_field(path: &Path, field: &str, value: &str) -> Result<(), String> {
    OffsetDateTime::parse(value, &Rfc3339)
        .map(|_| ())
        .map_err(|error| {
            format!(
                "invalid local dictionary {}: {field} is not an RFC 3339 date `{value}`: {error}",
                path.display()
            )
        })
}

/// Loads every valid `*.json` file from the local dictionary directory. Creates
/// the directory when missing. Invalid files are logged and skipped so one
/// corrupt file never prevents the rest of the dictionaries from loading.
pub(super) fn load_local_dictionaries(
    directory: &Path,
) -> Result<Vec<LocalDictionaryFile>, String> {
    fs::create_dir_all(directory).map_err(|error| {
        format!(
            "failed to create local dictionaries directory {}: {error}",
            directory.display()
        )
    })?;

    let read_dir = fs::read_dir(directory).map_err(|error| {
        format!(
            "failed to read local dictionaries directory {}: {error}",
            directory.display()
        )
    })?;

    let mut paths = Vec::new();
    for entry in read_dir {
        match entry {
            Ok(entry) => {
                let path = entry.path();
                let is_json = path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("json"));
                if is_json {
                    paths.push(path);
                }
            }
            Err(error) => log::warn!(
                "skipping unreadable entry in local dictionaries directory {}: {error}",
                directory.display()
            ),
        }
    }
    paths.sort();

    let mut dictionaries = Vec::new();
    let mut seen_ids = HashSet::new();
    for path in paths {
        match parse_local_dictionary_file(&path) {
            Ok(dictionary) => {
                if !seen_ids.insert(dictionary.id.clone()) {
                    log::warn!(
                        "skipping local dictionary {}: duplicate id `{}`",
                        path.display(),
                        dictionary.id
                    );
                    continue;
                }
                dictionaries.push(dictionary);
            }
            Err(error) => log::warn!("skipping local dictionary: {error}"),
        }
    }
    Ok(dictionaries)
}

/// Writes a local dictionary as pretty-printed JSON to `<id>.json`.
pub(super) fn save_local_dictionary(
    directory: &Path,
    dictionary: &LocalDictionaryFile,
) -> Result<(), String> {
    validate_dictionary_id(&dictionary.id)?;
    validate_dictionary_name(&dictionary.name)?;
    let path = dictionary_file_path(directory, &dictionary.id);
    validate_iso8601_field(&path, "createdOn", &dictionary.created_on)?;
    validate_iso8601_field(&path, "modifiedOn", &dictionary.modified_on)?;

    fs::create_dir_all(directory).map_err(|error| {
        format!(
            "failed to create local dictionaries directory {}: {error}",
            directory.display()
        )
    })?;
    let json = serde_json::to_string_pretty(dictionary).map_err(|error| {
        format!(
            "failed to serialize local dictionary `{}`: {error}",
            dictionary.name
        )
    })?;
    fs::write(&path, json).map_err(|error| {
        format!(
            "failed to write local dictionary {}: {error}",
            path.display()
        )
    })
}

/// Removes a local dictionary file; a file that is already missing is accepted.
pub(super) fn delete_local_dictionary_file(directory: &Path, id: &str) -> Result<(), String> {
    validate_dictionary_id(id)?;
    let path = dictionary_file_path(directory, id);
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "failed to delete local dictionary {}: {error}",
            path.display()
        )),
    }
}
