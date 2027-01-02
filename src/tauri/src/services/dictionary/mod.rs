//! Dictionary service: CEDICT loading, local dictionary persistence and CRUD,
//! pinyin conversion, definition links, lookup, fuzzy search, and
//! dictionary-aware Chinese segmentation for OCR.

mod local;
mod pinyin;
mod search;
mod tokenizer;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use uuid::Uuid;

use local::{LocalDictionaryFile, RawDictionaryEntry};
use search::SearchDocument;
use tokenizer::Tokenizer;

pub const DEFAULT_DICTIONARY_ID: &str = "default";
pub const DEFAULT_DICTIONARY_NAME: &str = "Default (CEDICT)";
const LOCAL_DICTIONARIES_DIR_NAME: &str = "dictionaries";

/// Links a CJK run inside a definition so the renderer can look it up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictionaryLink {
    pub word: String,
    pub start: usize,
}

/// Source metadata attached to each processed definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryDefinition {
    pub definition: String,
    pub source_dictionary_name: String,
    pub dictionary_type: DictionaryType,
    pub links: Vec<DictionaryLink>,
}

/// Dictionary ownership kind shared with the renderer contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DictionaryType {
    System,
    Custom,
}

/// Processed entry returned by lookup and search commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictionaryEntry {
    pub id: String,
    pub traditional: String,
    pub simplified: String,
    pub pinyin: String,
    pub definitions: Vec<DictionaryDefinition>,
}

/// Metadata for the dictionary list; dates use ISO 8601 UTC strings on the
/// Rust wire and are revived to `Date` by the renderer facade.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryMinimal {
    pub id: String,
    #[serde(rename = "type")]
    pub dictionary_type: DictionaryType,
    pub name: String,
    pub created_on: String,
    pub modified_on: String,
    pub word_count: usize,
}

/// Search scope shared with the renderer; `all` covers every dictionary and
/// `specific` narrows to `dictionaryId` when present.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DictionarySearchSpace {
    All,
    Specific,
}

/// Validated search options matching the renderer's `DictionarySearchOptions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionarySearchOptions {
    pub space: DictionarySearchSpace,
    #[serde(default)]
    pub dictionary_id: Option<String>,
    pub offset: usize,
    pub limit: usize,
}

/// Payload for creating a local dictionary; the service assigns id and dates.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateDictionaryPayload {
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
}

/// Payload for updating a local dictionary's name and optional source URL.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDictionaryPayload {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
}

/// Payload shared by creating and updating a local dictionary entry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateDictionaryEntryPayload {
    pub simplified: String,
    pub traditional: String,
    pub pinyin: String,
    pub definitions: Vec<String>,
}

/// Result status shared by entry create and update commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DictionaryEntryStatus {
    Success,
    Duplicate,
    Error,
}

/// Result wire shape for entry create/update commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictionaryEntryResult {
    pub status: DictionaryEntryStatus,
}

impl DictionaryEntryResult {
    const fn status(status: DictionaryEntryStatus) -> Self {
        Self { status }
    }
}

struct DictionaryCore {
    id: String,
    dictionary_type: DictionaryType,
    name: String,
    created_on: String,
    modified_on: String,
    word_map: HashMap<String, DictionaryEntry>,
    raw_simplified: Vec<String>,
    search_documents: Vec<SearchDocument>,
    words: Vec<String>,
}

impl DictionaryCore {
    fn minimal(&self) -> DictionaryMinimal {
        DictionaryMinimal {
            id: self.id.clone(),
            dictionary_type: self.dictionary_type,
            name: self.name.clone(),
            created_on: self.created_on.clone(),
            modified_on: self.modified_on.clone(),
            word_count: self.word_map.len(),
        }
    }

    #[cfg(test)]
    fn get_entries<'q>(&self, queries: impl IntoIterator<Item = &'q str>) -> Vec<DictionaryEntry> {
        get_entries_across(&[self], queries)
    }

    #[cfg(test)]
    fn get_entry(&self, query: &str) -> Option<DictionaryEntry> {
        let matches = self.get_entries(std::iter::once(query));
        if matches.len() == 1 {
            matches.into_iter().next()
        } else {
            None
        }
    }

    #[cfg(test)]
    fn search(&self, query: &str, options: &DictionarySearchOptions) -> Vec<DictionaryEntry> {
        let selects_default = match options.space {
            DictionarySearchSpace::All => true,
            DictionarySearchSpace::Specific => matches!(
                options.dictionary_id.as_deref(),
                None | Some("") | Some(DEFAULT_DICTIONARY_ID)
            ),
        };
        if !selects_default {
            return Vec::new();
        }
        search_in_dictionaries(&[self], query, options)
    }
}

struct LocalDictionary {
    core: DictionaryCore,
    raw_entries: Vec<RawDictionaryEntry>,
    url: Option<String>,
}

impl LocalDictionary {
    fn file(&self) -> LocalDictionaryFile {
        LocalDictionaryFile {
            id: self.core.id.clone(),
            name: self.core.name.clone(),
            raw_entries: self.raw_entries.clone(),
            url: self.url.clone(),
            created_on: self.core.created_on.clone(),
            modified_on: self.core.modified_on.clone(),
        }
    }
}

#[derive(Clone)]
struct DictionaryStore {
    default: Arc<DictionaryCore>,
    locals: Vec<Arc<LocalDictionary>>,
}

impl DictionaryStore {
    fn list_minimal(&self) -> Vec<DictionaryMinimal> {
        std::iter::once(self.default.minimal())
            .chain(self.locals.iter().map(|local| local.core.minimal()))
            .collect()
    }

    fn selected_dictionaries(&self, options: &DictionarySearchOptions) -> Vec<&DictionaryCore> {
        match options.space {
            DictionarySearchSpace::All => std::iter::once(self.default.as_ref())
                .chain(self.locals.iter().map(|local| &local.core))
                .collect(),
            DictionarySearchSpace::Specific => match options.dictionary_id.as_deref() {
                None | Some("") | Some(DEFAULT_DICTIONARY_ID) => vec![self.default.as_ref()],
                Some(id) => self
                    .locals
                    .iter()
                    .find(|local| local.core.id == id)
                    .map(|local| vec![&local.core])
                    .unwrap_or_default(),
            },
        }
    }

    fn all_cores(&self) -> Vec<&DictionaryCore> {
        std::iter::once(self.default.as_ref())
            .chain(self.locals.iter().map(|local| &local.core))
            .collect()
    }

    fn search(&self, query: &str, options: &DictionarySearchOptions) -> Vec<DictionaryEntry> {
        let dictionaries = self.selected_dictionaries(options);
        search_in_dictionaries(&dictionaries, query, options)
    }

    fn get_entry(&self, word: &str) -> Option<DictionaryEntry> {
        let dictionaries = self.all_cores();
        let matches = get_entries_across(&dictionaries, std::iter::once(word));
        if matches.len() == 1 {
            matches.into_iter().next()
        } else {
            None
        }
    }

    fn entries_for_words(&self, words: &[String]) -> Vec<DictionaryEntry> {
        let dictionaries = self.all_cores();
        get_entries_across(&dictionaries, words.iter().map(String::as_str))
    }

    fn all_words(&self) -> Vec<String> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut words = Vec::new();
        for core in self.all_cores() {
            for word in &core.words {
                if seen.insert(word.as_str()) {
                    words.push(word.clone());
                }
            }
        }
        words
    }
}

fn append_entry_across(
    dictionaries: &[&DictionaryCore],
    entries: &mut HashMap<String, DictionaryEntry>,
    insertion_order: &mut Vec<String>,
    query: &str,
) -> bool {
    let mut found = false;
    for dictionary in dictionaries {
        let Some(source) = dictionary.word_map.get(query) else {
            continue;
        };
        found = true;
        if let Some(existing) = entries.get_mut(query) {
            existing
                .definitions
                .extend(source.definitions.iter().cloned());
        } else {
            entries.insert(query.to_string(), source.clone());
            insertion_order.push(query.to_string());
        }
    }
    found
}

fn get_entries_across<'q>(
    dictionaries: &[&DictionaryCore],
    queries: impl IntoIterator<Item = &'q str>,
) -> Vec<DictionaryEntry> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut entries: HashMap<String, DictionaryEntry> = HashMap::new();
    let mut insertion_order: Vec<String> = Vec::new();

    for query in queries {
        if !seen.insert(query) {
            continue;
        }
        if append_entry_across(dictionaries, &mut entries, &mut insertion_order, query) {
            continue;
        }
        for character in query.chars() {
            let single = character.to_string();
            append_entry_across(dictionaries, &mut entries, &mut insertion_order, &single);
        }
    }

    insertion_order
        .into_iter()
        .map(|key| {
            entries
                .remove(&key)
                .expect("entry key came from the entry map")
        })
        .collect()
}

fn search_in_dictionaries(
    dictionaries: &[&DictionaryCore],
    query: &str,
    options: &DictionarySearchOptions,
) -> Vec<DictionaryEntry> {
    if dictionaries.is_empty() {
        return Vec::new();
    }

    let entries = if query.is_empty() {
        let queries = dictionaries
            .iter()
            .flat_map(|dictionary| dictionary.raw_simplified.iter().map(String::as_str));
        get_entries_across(dictionaries, queries)
    } else {
        let mut documents: Vec<&SearchDocument> = Vec::new();
        let mut document_sources: Vec<(usize, usize)> = Vec::new();
        for (dictionary_index, dictionary) in dictionaries.iter().enumerate() {
            for (raw_index, document) in dictionary.search_documents.iter().enumerate() {
                documents.push(document);
                document_sources.push((dictionary_index, raw_index));
            }
        }
        let matched_indices = search::search_documents(query, &documents);
        let queries = matched_indices.into_iter().map(|index| {
            let (dictionary_index, raw_index) = document_sources[index];
            dictionaries[dictionary_index].raw_simplified[raw_index].as_str()
        });
        get_entries_across(dictionaries, queries)
    };

    let start = options.offset.min(entries.len());
    let end = start.saturating_add(options.limit).min(entries.len());
    entries[start..end].to_vec()
}

struct ServiceInner {
    path: PathBuf,
    dictionaries_dir: PathBuf,
    cache: Mutex<Option<Result<Arc<DictionaryStore>, String>>>,
    state_gate: tokio::sync::Mutex<()>,
    tokenizer: Arc<Tokenizer>,
}

/// Managed dictionary service. Loading happens on first use (or in a spawned
/// background task) so Tauri startup is never blocked by parsing CEDICT or
/// local dictionary files.
#[derive(Clone)]
pub struct DictionaryService {
    inner: Arc<ServiceInner>,
}

impl DictionaryService {
    pub fn new(path: PathBuf, dictionaries_dir: PathBuf) -> Self {
        Self {
            inner: Arc::new(ServiceInner {
                path,
                dictionaries_dir,
                cache: Mutex::new(None),
                state_gate: tokio::sync::Mutex::new(()),
                tokenizer: Arc::new(Tokenizer::new()),
            }),
        }
    }

    /// Starts loading dictionaries without blocking shutdown or setup;
    /// failures are logged and still returned by the first command that needs
    /// the data.
    pub fn start_background_init(&self) {
        log::trace!("starting dictionary background initialization");
        let service = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(error) = service.ensure_loaded().await {
                log::error!("dictionary service failed to initialize: {error}");
            }
        });
    }

    fn cached(&self) -> Option<Result<Arc<DictionaryStore>, String>> {
        self.inner
            .cache
            .lock()
            .expect("dictionary cache lock poisoned")
            .clone()
    }

    async fn ensure_loaded(&self) -> Result<Arc<DictionaryStore>, String> {
        if let Some(cached) = self.cached() {
            return cached;
        }

        let _gate = self.inner.state_gate.lock().await;
        self.ensure_loaded_locked().await
    }

    async fn ensure_loaded_locked(&self) -> Result<Arc<DictionaryStore>, String> {
        if let Some(cached) = self.cached() {
            return cached;
        }

        let path = self.inner.path.clone();
        let dictionaries_dir = self.inner.dictionaries_dir.clone();
        let result =
            match tokio::task::spawn_blocking(move || load_store(&path, &dictionaries_dir)).await {
                Ok(Ok(store)) => Ok(Arc::new(store)),
                Ok(Err(error)) => Err(error),
                Err(error) => Err(format!("dictionary initialization task failed: {error}")),
            };
        if result.is_ok() {
            log::trace!("dictionary store loaded");
        }
        let mut cache = self
            .inner
            .cache
            .lock()
            .expect("dictionary cache lock poisoned");
        *cache = Some(result.clone());
        result
    }

    async fn with_store_update<T, F>(&self, update: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce(Arc<DictionaryStore>, &Path) -> Result<(DictionaryStore, T), String>
            + Send
            + 'static,
    {
        let _gate = self.inner.state_gate.lock().await;
        let store = self.ensure_loaded_locked().await?;

        let dictionaries_dir = self.inner.dictionaries_dir.clone();
        let old_store = Arc::clone(&store);
        let (new_store, result) =
            tokio::task::spawn_blocking(move || update(store, &dictionaries_dir))
                .await
                .map_err(|error| format!("dictionary update task failed: {error}"))??;
        let new_store = Arc::new(new_store);
        {
            let mut cache = self
                .inner
                .cache
                .lock()
                .expect("dictionary cache lock poisoned");
            *cache = Some(Ok(Arc::clone(&new_store)));
        }

        let tokenizer = Arc::clone(&self.inner.tokenizer);
        if let Err(error) = tokio::task::spawn_blocking(move || {
            let old_words = old_store.all_words();
            let new_words = new_store.all_words();
            tokenizer.sync_words(&old_words, &new_words);
        })
        .await
        {
            log::error!("failed to update dictionary tokenizer: {error}");
        }

        Ok(result)
    }

    pub async fn list_dictionaries(&self) -> Result<Vec<DictionaryMinimal>, String> {
        let store = self.ensure_loaded().await?;
        let dictionaries = store.list_minimal();
        log::trace!("listed {} dictionaries", dictionaries.len());
        Ok(dictionaries)
    }

    pub async fn search(
        &self,
        query: &str,
        options: &DictionarySearchOptions,
    ) -> Result<Vec<DictionaryEntry>, String> {
        let store = self.ensure_loaded().await?;
        let results = store.search(query, options);
        log::trace!(
            "dictionary search for {} characters returned {} results",
            query.chars().count(),
            results.len()
        );
        Ok(results)
    }

    pub async fn entry_of_word(&self, word: &str) -> Result<Option<DictionaryEntry>, String> {
        let store = self.ensure_loaded().await?;
        let entry = store.get_entry(word);
        log::trace!("dictionary lookup found entry: {}", entry.is_some());
        Ok(entry)
    }

    pub async fn entries_for_words(
        &self,
        words: &[String],
    ) -> Result<Vec<DictionaryEntry>, String> {
        let store = self.ensure_loaded().await?;
        let entries = store.entries_for_words(words);
        log::trace!(
            "dictionary lookup across {} words returned {} entries",
            words.len(),
            entries.len()
        );
        Ok(entries)
    }

    pub async fn segment_text(&self, text: &str) -> Result<Vec<String>, String> {
        let store = self.ensure_loaded().await?;
        let tokenizer = Arc::clone(&self.inner.tokenizer);
        let text = text.to_string();
        let tokens =
            tokio::task::spawn_blocking(move || tokenizer.segment(|| store.all_words(), &text))
                .await
                .map_err(|error| format!("dictionary segmentation task failed: {error}"))?;
        log::trace!("segmented text into {} tokens", tokens.len());
        Ok(tokens)
    }

    pub async fn create_dictionary(
        &self,
        payload: CreateDictionaryPayload,
    ) -> Result<DictionaryMinimal, String> {
        local::validate_dictionary_name(&payload.name)?;
        let dictionary = self
            .with_store_update(move |store, directory| {
                let now = current_iso8601();
                let id = Uuid::new_v4().to_string();
                let core = build_core(&[], &id, DictionaryType::Custom, &payload.name, &now, &now);
                let local = LocalDictionary {
                    core,
                    raw_entries: Vec::new(),
                    url: payload.url,
                };
                local::save_local_dictionary(directory, &local.file())?;
                let minimal = local.core.minimal();
                let mut new_store = (*store).clone();
                new_store.locals.push(Arc::new(local));
                Ok((new_store, minimal))
            })
            .await?;
        log::trace!(
            "created dictionary `{}` ({})",
            dictionary.name,
            dictionary.id
        );
        Ok(dictionary)
    }

    pub async fn update_dictionary(
        &self,
        payload: UpdateDictionaryPayload,
    ) -> Result<DictionaryMinimal, String> {
        local::validate_dictionary_id(&payload.id)?;
        local::validate_dictionary_name(&payload.name)?;
        let dictionary = self
            .with_store_update(move |store, directory| {
                let index = store
                    .locals
                    .iter()
                    .position(|local| local.core.id == payload.id)
                    .ok_or_else(|| format!("local dictionary not found: {}", payload.id))?;
                let existing = &store.locals[index];
                let updated = rebuild_local(
                    existing,
                    existing.raw_entries.clone(),
                    payload.name,
                    payload.url,
                    current_iso8601(),
                );
                local::save_local_dictionary(directory, &updated.file())?;
                let minimal = updated.core.minimal();
                let mut new_store = (*store).clone();
                new_store.locals[index] = Arc::new(updated);
                Ok((new_store, minimal))
            })
            .await?;
        log::trace!(
            "updated dictionary `{}` ({})",
            dictionary.name,
            dictionary.id
        );
        Ok(dictionary)
    }

    pub async fn delete_dictionary(&self, id: &str) -> Result<(), String> {
        local::validate_dictionary_id(id)?;
        log::trace!("deleting dictionary {id}");
        let id = id.to_string();
        self.with_store_update(move |store, directory| {
            let index = store
                .locals
                .iter()
                .position(|local| local.core.id == id)
                .ok_or_else(|| format!("local dictionary not found: {id}"))?;
            local::delete_local_dictionary_file(directory, &id)?;
            let mut new_store = (*store).clone();
            new_store.locals.remove(index);
            Ok((new_store, ()))
        })
        .await
    }

    pub async fn create_dictionary_entry(
        &self,
        dictionary_id: &str,
        payload: CreateDictionaryEntryPayload,
    ) -> Result<DictionaryEntryResult, String> {
        let dictionary_id = dictionary_id.to_string();
        let logged_dictionary_id = dictionary_id.clone();
        let result = self
            .with_store_update(move |store, directory| {
                if let Err(error) = validate_entry_payload(&payload) {
                    log::warn!("rejected dictionary entry: {error}");
                    return Ok((
                        (*store).clone(),
                        DictionaryEntryResult::status(DictionaryEntryStatus::Error),
                    ));
                }

                let Some(index) = store
                    .locals
                    .iter()
                    .position(|local| local.core.id == dictionary_id)
                else {
                    return Ok((
                        (*store).clone(),
                        DictionaryEntryResult::status(DictionaryEntryStatus::Error),
                    ));
                };
                let existing = &store.locals[index];
                if existing.core.word_map.contains_key(&payload.simplified) {
                    return Ok((
                        (*store).clone(),
                        DictionaryEntryResult::status(DictionaryEntryStatus::Duplicate),
                    ));
                }

                let mut raw_entries = existing.raw_entries.clone();
                raw_entries.push(RawDictionaryEntry {
                    id: Uuid::new_v4().to_string(),
                    simplified: payload.simplified,
                    traditional: payload.traditional,
                    pinyin: payload.pinyin,
                    definitions: payload.definitions.join("/"),
                });
                let updated = rebuild_local(
                    existing,
                    raw_entries,
                    existing.core.name.clone(),
                    existing.url.clone(),
                    current_iso8601(),
                );
                local::save_local_dictionary(directory, &updated.file())?;
                let mut new_store = (*store).clone();
                new_store.locals[index] = Arc::new(updated);
                Ok((
                    new_store,
                    DictionaryEntryResult::status(DictionaryEntryStatus::Success),
                ))
            })
            .await?;
        log::trace!(
            "create dictionary entry in {logged_dictionary_id} completed: {:?}",
            result.status
        );
        Ok(result)
    }

    pub async fn update_dictionary_entry(
        &self,
        dictionary_id: &str,
        entry_id: &str,
        payload: CreateDictionaryEntryPayload,
    ) -> Result<DictionaryEntryResult, String> {
        let dictionary_id = dictionary_id.to_string();
        let entry_id = entry_id.to_string();
        let logged_dictionary_id = dictionary_id.clone();
        let logged_entry_id = entry_id.clone();
        let result = self
            .with_store_update(move |store, directory| {
                if let Err(error) = validate_entry_payload(&payload) {
                    log::warn!("rejected dictionary entry: {error}");
                    return Ok((
                        (*store).clone(),
                        DictionaryEntryResult::status(DictionaryEntryStatus::Error),
                    ));
                }

                let Some(index) = store
                    .locals
                    .iter()
                    .position(|local| local.core.id == dictionary_id)
                else {
                    return Ok((
                        (*store).clone(),
                        DictionaryEntryResult::status(DictionaryEntryStatus::Error),
                    ));
                };
                let existing = &store.locals[index];
                let Some(entry_index) = existing
                    .raw_entries
                    .iter()
                    .position(|entry| entry.id == entry_id)
                else {
                    return Ok((
                        (*store).clone(),
                        DictionaryEntryResult::status(DictionaryEntryStatus::Error),
                    ));
                };

                if payload.simplified != existing.raw_entries[entry_index].simplified
                    && existing.core.word_map.contains_key(&payload.simplified)
                {
                    return Ok((
                        (*store).clone(),
                        DictionaryEntryResult::status(DictionaryEntryStatus::Duplicate),
                    ));
                }

                let mut raw_entries = existing.raw_entries.clone();
                let entry = &mut raw_entries[entry_index];
                entry.simplified = payload.simplified;
                entry.traditional = payload.traditional;
                entry.pinyin = payload.pinyin;
                entry.definitions = payload.definitions.join("/");

                let updated = rebuild_local(
                    existing,
                    raw_entries,
                    existing.core.name.clone(),
                    existing.url.clone(),
                    current_iso8601(),
                );
                local::save_local_dictionary(directory, &updated.file())?;
                let mut new_store = (*store).clone();
                new_store.locals[index] = Arc::new(updated);
                Ok((
                    new_store,
                    DictionaryEntryResult::status(DictionaryEntryStatus::Success),
                ))
            })
            .await?;
        log::trace!(
            "update dictionary entry {logged_entry_id} in {logged_dictionary_id} completed: {:?}",
            result.status
        );
        Ok(result)
    }

    pub async fn delete_dictionary_entry(
        &self,
        dictionary_id: &str,
        entry_id: &str,
    ) -> Result<(), String> {
        let dictionary_id = dictionary_id.to_string();
        let entry_id = entry_id.to_string();
        let logged_dictionary_id = dictionary_id.clone();
        let logged_entry_id = entry_id.clone();
        self.with_store_update(move |store, directory| {
            let index = store
                .locals
                .iter()
                .position(|local| local.core.id == dictionary_id)
                .ok_or_else(|| format!("local dictionary not found: {dictionary_id}"))?;
            let existing = &store.locals[index];
            let entry_index = existing
                .raw_entries
                .iter()
                .position(|entry| entry.id == entry_id)
                .ok_or_else(|| format!("dictionary entry not found: {entry_id}"))?;

            let mut raw_entries = existing.raw_entries.clone();
            raw_entries.remove(entry_index);
            let updated = rebuild_local(
                existing,
                raw_entries,
                existing.core.name.clone(),
                existing.url.clone(),
                current_iso8601(),
            );
            local::save_local_dictionary(directory, &updated.file())?;
            let mut new_store = (*store).clone();
            new_store.locals[index] = Arc::new(updated);
            Ok((new_store, ()))
        })
        .await?;
        log::trace!("deleted dictionary entry {logged_entry_id} from {logged_dictionary_id}");
        Ok(())
    }
}

fn validate_entry_payload(payload: &CreateDictionaryEntryPayload) -> Result<(), String> {
    if payload.simplified.trim().is_empty() {
        return Err("dictionary entry simplified word must not be empty".to_string());
    }
    if payload.traditional.trim().is_empty() {
        return Err("dictionary entry traditional word must not be empty".to_string());
    }
    if payload.pinyin.trim().is_empty() {
        return Err("dictionary entry pinyin must not be empty".to_string());
    }
    if payload
        .definitions
        .iter()
        .all(|definition| definition.trim().is_empty())
    {
        return Err("dictionary entry needs at least one definition".to_string());
    }
    Ok(())
}

fn rebuild_local(
    existing: &LocalDictionary,
    raw_entries: Vec<RawDictionaryEntry>,
    name: String,
    url: Option<String>,
    modified_on: String,
) -> LocalDictionary {
    let core = build_core(
        &raw_entries,
        &existing.core.id,
        DictionaryType::Custom,
        &name,
        &existing.core.created_on,
        &modified_on,
    );
    LocalDictionary {
        core,
        raw_entries,
        url,
    }
}

fn build_local_dictionary(file: LocalDictionaryFile) -> LocalDictionary {
    let core = build_core(
        &file.raw_entries,
        &file.id,
        DictionaryType::Custom,
        &file.name,
        &file.created_on,
        &file.modified_on,
    );
    LocalDictionary {
        core,
        raw_entries: file.raw_entries,
        url: file.url,
    }
}

fn load_store(path: &Path, dictionaries_dir: &Path) -> Result<DictionaryStore, String> {
    let default = load_dictionary(path)?;
    let local_files = local::load_local_dictionaries(dictionaries_dir)?;
    let locals = local_files
        .into_iter()
        .map(|file| Arc::new(build_local_dictionary(file)))
        .collect();
    Ok(DictionaryStore {
        default: Arc::new(default),
        locals,
    })
}

/// Builds the managed dictionary service and resolves the CEDICT location:
/// manifest `../../public` in dev, `resource_dir()/cedict_ts.u8` in production.
/// Local dictionaries live under `<app_data_dir>/dictionaries`.
pub fn create_service(app: &AppHandle) -> Result<DictionaryService, String> {
    let path = if tauri::is_dev() {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../public/cedict_ts.u8")
    } else {
        app.path()
            .resource_dir()
            .map_err(|error| format!("failed to resolve the resource directory: {error}"))?
            .join("cedict_ts.u8")
    };
    let dictionaries_dir = crate::paths::app_data_dir(app)?.join(LOCAL_DICTIONARIES_DIR_NAME);
    Ok(DictionaryService::new(path, dictionaries_dir))
}

fn load_dictionary(path: &Path) -> Result<DictionaryCore, String> {
    let text = fs::read_to_string(path).map_err(|error| match error.kind() {
        ErrorKind::NotFound => format!("missing CEDICT dictionary file: {}", path.display()),
        ErrorKind::InvalidData => {
            format!("corrupt CEDICT dictionary file {}: {error}", path.display())
        }
        _ => format!(
            "failed to read CEDICT dictionary file {}: {error}",
            path.display()
        ),
    })?;

    let raw_entries = parse_cedict(&text);
    if raw_entries.is_empty() {
        return Err(format!(
            "corrupt CEDICT dictionary file {}: no valid entries",
            path.display()
        ));
    }
    Ok(build_dictionary(raw_entries))
}

fn parse_cedict(text: &str) -> Vec<RawDictionaryEntry> {
    let mut entries = Vec::new();
    for line in text.split('\n') {
        if let Some((traditional, simplified, pinyin, definitions)) = parse_cedict_line(line) {
            entries.push(RawDictionaryEntry {
                id: Uuid::new_v4().to_string(),
                traditional: traditional.to_string(),
                simplified: simplified.to_string(),
                pinyin: pinyin.to_lowercase(),
                definitions: definitions.to_string(),
            });
        }
    }
    entries
}

/// Parses one CC-CEDICT line (`traditional simplified [pinyin] /definitions/`).
/// Requires non-empty whitespace-separated fields and only whitespace after
/// the closing slash. Malformed lines and comment headers return `None`.
fn parse_cedict_line(line: &str) -> Option<(&str, &str, &str, &str)> {
    let traditional_end = line.find(char::is_whitespace)?;
    if traditional_end == 0 {
        return None;
    }
    let traditional = &line[..traditional_end];
    let rest = trim_required_whitespace(&line[traditional_end..])?;

    let simplified_end = rest.find(char::is_whitespace)?;
    if simplified_end == 0 {
        return None;
    }
    let simplified = &rest[..simplified_end];
    let rest = trim_required_whitespace(&rest[simplified_end..])?;

    let rest = rest.strip_prefix('[')?;
    let pinyin_end = rest.find(']')?;
    if pinyin_end == 0 {
        return None;
    }
    let pinyin = &rest[..pinyin_end];
    let rest = trim_required_whitespace(&rest[pinyin_end + 1..])?;
    let rest = rest.strip_prefix('/')?;

    let definitions_end = rest.rfind('/')?;
    let definitions = &rest[..definitions_end];
    let trailing = &rest[definitions_end + 1..];
    if !trailing.chars().all(char::is_whitespace) {
        return None;
    }

    Some((traditional, simplified, pinyin, definitions))
}

fn trim_required_whitespace(value: &str) -> Option<&str> {
    let trimmed = value.trim_start_matches(char::is_whitespace);
    if trimmed.len() == value.len() {
        None
    } else {
        Some(trimmed)
    }
}

fn build_dictionary(raw_entries: Vec<RawDictionaryEntry>) -> DictionaryCore {
    let timestamp = current_iso8601();
    build_core(
        &raw_entries,
        DEFAULT_DICTIONARY_ID,
        DictionaryType::System,
        DEFAULT_DICTIONARY_NAME,
        &timestamp,
        &timestamp,
    )
}

/// Definition prefixes that only describe a variant without adding a meaning.
const VARIANT_NOTE_PREFIXES: [&str; 4] = [
    "alternative form",
    "also pr.",
    "also pronounced",
    "taiwan pr.",
];

/// Returns true when every non-empty definition is a variant reference or note.
fn is_variant_only_entry(definitions: &str) -> bool {
    let mut has_variant_reference = false;
    let mut has_segment = false;
    for definition in definitions
        .split('/')
        .map(str::trim)
        .filter(|definition| !definition.is_empty())
    {
        has_segment = true;
        if contains_variant_reference(definition) {
            has_variant_reference = true;
        } else if !is_variant_note(definition) {
            return false;
        }
    }
    has_segment && has_variant_reference
}

fn contains_variant_reference(definition: &str) -> bool {
    let normalized = definition.to_lowercase();
    normalized.match_indices("variant of").any(|(start, _)| {
        let before = normalized[..start].chars().next_back();
        let after = normalized[start + "variant of".len()..].chars().next();
        !matches!(before, Some(character) if character.is_alphabetic())
            && !matches!(after, Some(character) if character.is_alphabetic())
    })
}

fn is_variant_note(definition: &str) -> bool {
    let normalized = definition.to_lowercase();
    VARIANT_NOTE_PREFIXES
        .iter()
        .any(|prefix| normalized.starts_with(prefix))
}

fn build_core(
    raw_entries: &[RawDictionaryEntry],
    id: &str,
    dictionary_type: DictionaryType,
    name: &str,
    created_on: &str,
    modified_on: &str,
) -> DictionaryCore {
    let mut word_map: HashMap<String, DictionaryEntry> = HashMap::new();
    let mut raw_simplified = Vec::with_capacity(raw_entries.len());
    let mut search_documents = Vec::with_capacity(raw_entries.len());
    let mut words = Vec::new();
    let mut seen_words: HashSet<String> = HashSet::new();

    for raw in raw_entries {
        for word in [&raw.traditional, &raw.simplified] {
            if !word.trim().is_empty() && seen_words.insert(word.clone()) {
                words.push(word.clone());
            }
        }

        let is_variant = is_variant_only_entry(&raw.definitions);
        let (converted_pinyin, converted_definitions) = if is_variant {
            (raw.pinyin.to_lowercase(), raw.definitions.clone())
        } else {
            let converted_pinyin = pinyin::convert_num_to_symbol(&raw.pinyin.to_lowercase());
            let converted_definitions = convert_definition_pinyin(&raw.definitions);
            let processed: Vec<DictionaryDefinition> = converted_definitions
                .split('/')
                .map(|definition| DictionaryDefinition {
                    definition: definition.to_string(),
                    source_dictionary_name: name.to_string(),
                    dictionary_type,
                    links: definition_links(definition),
                })
                .collect();

            if let Some(existing) = word_map.get_mut(&raw.simplified) {
                existing.definitions.extend(processed);
            } else {
                word_map.insert(
                    raw.simplified.clone(),
                    DictionaryEntry {
                        id: raw.id.clone(),
                        traditional: raw.traditional.clone(),
                        simplified: raw.simplified.clone(),
                        pinyin: converted_pinyin.clone(),
                        definitions: processed,
                    },
                );
            }
            (converted_pinyin, converted_definitions)
        };

        search_documents.push(SearchDocument::new([
            &raw.traditional,
            &raw.simplified,
            &converted_pinyin,
            &converted_definitions,
        ]));
        raw_simplified.push(raw.simplified.clone());
    }

    DictionaryCore {
        id: id.to_string(),
        dictionary_type,
        name: name.to_string(),
        created_on: created_on.to_string(),
        modified_on: modified_on.to_string(),
        word_map,
        raw_simplified,
        search_documents,
        words,
    }
}

/// Converts numeric pinyin tokens inside bracketed `[...]` definition text.
/// Each matching token is replaced by its tone-mark form at the first literal
/// occurrence in the current definitions string.
fn convert_definition_pinyin(input: &str) -> String {
    let mut current = input.to_string();
    for bracketed in bracket_matches(input) {
        for token in inner_pinyin_matches(&bracketed) {
            let converted = pinyin::convert_num_to_symbol(&token.to_lowercase());
            current = current.replacen(&token, &converted, 1);
        }
    }
    current
}

/// Finds non-overlapping bracketed `[...]` segments on a single line.
fn bracket_matches(input: &str) -> Vec<String> {
    let mut matches = Vec::new();
    let mut cursor = 0;
    while let Some(open_offset) = input[cursor..].find('[') {
        let open = cursor + open_offset;
        let Some(close_offset) = input[open + 1..].find(']') else {
            break;
        };
        let close = open + 1 + close_offset;
        matches.push(input[open..=close].to_string());
        cursor = close + 1;
    }
    matches
}

/// Finds ASCII alphabetic tokens ending in a tone digit `1` through `4`.
fn inner_pinyin_matches(input: &str) -> Vec<String> {
    let bytes = input.as_bytes();
    let mut matches = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index].is_ascii_alphabetic() {
            let start = index;
            while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
                index += 1;
            }
            if index < bytes.len() && (b'1'..=b'4').contains(&bytes[index]) {
                matches.push(input[start..=index].to_string());
                index += 1;
            }
        } else {
            index += 1;
        }
    }
    matches
}

/// CJK Unified Ideograph runs (`U+4E00..=U+9FFF`) with UTF-16 offsets.
fn definition_links(definition: &str) -> Vec<DictionaryLink> {
    let mut links = Vec::new();
    let mut utf16_offset = 0;
    let mut run = String::new();
    let mut run_start = 0;

    for character in definition.chars() {
        if ('\u{4E00}'..='\u{9FFF}').contains(&character) {
            if run.is_empty() {
                run_start = utf16_offset;
            }
            run.push(character);
        } else if !run.is_empty() {
            links.push(DictionaryLink {
                word: std::mem::take(&mut run),
                start: run_start,
            });
        }
        utf16_offset += character.len_utf16();
    }
    if !run.is_empty() {
        links.push(DictionaryLink {
            word: run,
            start: run_start,
        });
    }
    links
}

fn current_iso8601() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .expect("current UTC time should format as RFC 3339")
}

#[tauri::command]
pub async fn get_dictionary_entry_of_word(
    word: String,
    service: State<'_, DictionaryService>,
) -> Result<Option<DictionaryEntry>, String> {
    service.entry_of_word(&word).await
}

#[tauri::command]
pub async fn search_dictionaries(
    query_string: String,
    options: DictionarySearchOptions,
    service: State<'_, DictionaryService>,
) -> Result<Vec<DictionaryEntry>, String> {
    service.search(&query_string, &options).await
}

#[tauri::command]
pub async fn get_dictionaries(
    service: State<'_, DictionaryService>,
) -> Result<Vec<DictionaryMinimal>, String> {
    service.list_dictionaries().await
}

#[tauri::command]
pub async fn create_dictionary(
    dictionary: CreateDictionaryPayload,
    service: State<'_, DictionaryService>,
) -> Result<DictionaryMinimal, String> {
    service.create_dictionary(dictionary).await
}

#[tauri::command]
pub async fn update_dictionary(
    dictionary: UpdateDictionaryPayload,
    service: State<'_, DictionaryService>,
) -> Result<DictionaryMinimal, String> {
    service.update_dictionary(dictionary).await
}

#[tauri::command]
pub async fn delete_dictionary(
    id: String,
    service: State<'_, DictionaryService>,
) -> Result<(), String> {
    service.delete_dictionary(&id).await
}

#[tauri::command]
pub async fn create_dictionary_entry(
    dictionary_id: String,
    entry: CreateDictionaryEntryPayload,
    service: State<'_, DictionaryService>,
) -> Result<DictionaryEntryResult, String> {
    service.create_dictionary_entry(&dictionary_id, entry).await
}

#[tauri::command]
pub async fn update_dictionary_entry(
    dictionary_id: String,
    entry_id: String,
    payload: CreateDictionaryEntryPayload,
    service: State<'_, DictionaryService>,
) -> Result<DictionaryEntryResult, String> {
    service
        .update_dictionary_entry(&dictionary_id, &entry_id, payload)
        .await
}

#[tauri::command]
pub async fn delete_dictionary_entry(
    dictionary_id: String,
    entry_id: String,
    service: State<'_, DictionaryService>,
) -> Result<(), String> {
    service
        .delete_dictionary_entry(&dictionary_id, &entry_id)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    const SAMPLE_CEDICT: &str = include_str!("../../../tests/fixtures/dictionary_sample.u8");
    const SAMPLE_EXPECTED: &str =
        include_str!("../../../tests/fixtures/dictionary_sample_expected.json");
    const REAL_EXPECTED: &str =
        include_str!("../../../tests/fixtures/dictionary_real_expected.json");

    struct TestDirectory {
        path: PathBuf,
    }

    impl TestDirectory {
        fn new() -> Self {
            Self {
                path: std::env::temp_dir().join(format!("fanyi-dict-test-{}", Uuid::new_v4())),
            }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn sample_dictionary() -> DictionaryCore {
        build_dictionary(parse_cedict(SAMPLE_CEDICT))
    }

    fn fixture_path(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    fn test_service(dictionaries_dir: PathBuf) -> DictionaryService {
        DictionaryService::new(fixture_path("dictionary_sample.u8"), dictionaries_dir)
    }

    fn fixture_service_with_local(temp: &TestDirectory) -> DictionaryService {
        let dictionaries_dir = temp.path().join("dictionaries");
        fs::create_dir_all(&dictionaries_dir).expect("dictionaries directory should be created");
        fs::copy(
            fixture_path("local_dictionary.json"),
            dictionaries_dir.join("local-favorites.json"),
        )
        .expect("local fixture should copy");
        test_service(dictionaries_dir)
    }

    fn dictionary_payload(name: &str) -> CreateDictionaryPayload {
        CreateDictionaryPayload {
            name: name.to_string(),
            url: Some("https://example.com/dictionary".to_string()),
        }
    }

    fn entry_payload(simplified: &str) -> CreateDictionaryEntryPayload {
        CreateDictionaryEntryPayload {
            simplified: simplified.to_string(),
            traditional: simplified.replace("气", "氣").replace("词", "詞"),
            pinyin: "tian1 qi4 hen3 hao3".to_string(),
            definitions: vec!["great weather".to_string(), "nice day".to_string()],
        }
    }

    fn all_dictionaries_options() -> DictionarySearchOptions {
        DictionarySearchOptions {
            space: DictionarySearchSpace::All,
            dictionary_id: None,
            offset: 0,
            limit: 10,
        }
    }

    fn specific_options(dictionary_id: &str) -> DictionarySearchOptions {
        DictionarySearchOptions {
            space: DictionarySearchSpace::Specific,
            dictionary_id: Some(dictionary_id.to_string()),
            offset: 0,
            limit: 10,
        }
    }

    fn real_dictionary() -> &'static DictionaryCore {
        static REAL: OnceLock<DictionaryCore> = OnceLock::new();
        REAL.get_or_init(|| {
            load_dictionary(
                &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../public/cedict_ts.u8"),
            )
            .expect("real CEDICT should load")
        })
    }

    fn without_id(entry: &DictionaryEntry) -> serde_json::Value {
        let mut value = serde_json::to_value(entry).expect("entry should serialize");
        let _ = value
            .as_object_mut()
            .expect("entry serializes as an object")
            .remove("id");
        value
    }

    #[test]
    fn when_parsing_sample_cedict_then_malformed_and_header_lines_are_skipped() {
        let entries = parse_cedict(SAMPLE_CEDICT);

        assert_eq!(entries.len(), 36);
        assert!(entries
            .iter()
            .all(|entry| entry.simplified != "INVALID LINE"));
        assert!(entries.iter().any(|entry| entry.simplified == "你好"));
    }

    #[test]
    fn when_parsing_comments_blank_lines_and_malformed_lines_then_none_become_entries() {
        let text =
            "# CC-CEDICT\n\nINVALID LINE\nORPHAN [ni3] /no second/\n傳統 传统 [ni3 hao3] /hello/\n";
        let parsed = parse_cedict(text);

        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].simplified, "传统");
    }

    #[test]
    fn when_parsing_entries_then_pinyin_and_definition_conversion_is_applied() {
        let raw = parse_cedict(
            "測試 测试 [ce4 shi4] /to test [ni3 hao3]/see 你好[Ni3]/see 见 [lv4 ma5]/\n",
        );
        let dictionary = build_dictionary(raw);
        let entry = dictionary
            .word_map
            .get("测试")
            .expect("entry should be indexed");

        assert_eq!(entry.pinyin, "cè shì");
        assert_eq!(entry.definitions[0].definition, "to test [nǐ hǎo]");
        assert_eq!(entry.definitions[1].definition, "see 你好[nǐ]");
        assert_eq!(entry.definitions[2].definition, "see 见 [lǜ ma5]");
    }

    #[test]
    fn when_entry_definitions_contain_cjk_runs_then_links_use_utf16_offsets() {
        let raw =
            parse_cedict("測試 测试 [ce4 shi4] /CL:臺|台[tai2]/hello 你好 and 世界!/emoji 😀見/\n");
        let dictionary = build_dictionary(raw);
        let definitions = &dictionary
            .word_map
            .get("测试")
            .expect("entry should be indexed")
            .definitions;

        assert_eq!(
            definitions[0].links,
            vec![
                DictionaryLink {
                    word: "臺".to_string(),
                    start: 3
                },
                DictionaryLink {
                    word: "台".to_string(),
                    start: 5
                },
            ]
        );
        assert_eq!(
            definitions[1].links,
            vec![
                DictionaryLink {
                    word: "你好".to_string(),
                    start: 6
                },
                DictionaryLink {
                    word: "世界".to_string(),
                    start: 13
                },
            ]
        );
        assert_eq!(
            definitions[2].links,
            vec![DictionaryLink {
                word: "見".to_string(),
                start: 8
            }]
        );
    }

    #[test]
    fn when_definitions_contain_pinyin_tokens_then_first_literal_occurrence_is_replaced() {
        let raw =
            parse_cedict("測試 测试 [ce4 shi4] /outside ni3 and [ni3]/see [ni3]/also [ni3]/\n");
        let dictionary = build_dictionary(raw);
        let definitions = &dictionary
            .word_map
            .get("测试")
            .expect("entry should be indexed")
            .definitions;

        assert_eq!(definitions[0].definition, "outside nǐ and [nǐ]");
        assert_eq!(definitions[1].definition, "see [nǐ]");
        assert_eq!(definitions[2].definition, "also [ni3]");
    }

    #[test]
    fn when_entries_are_variant_of_then_word_map_skips_but_raw_search_rows_keep_them() {
        let dictionary = sample_dictionary();

        assert_eq!(dictionary.word_map.len(), 33);
        assert!(!dictionary.word_map.contains_key("变体"));
        assert!(dictionary
            .raw_simplified
            .iter()
            .any(|simplified| simplified == "变体"));
        assert_eq!(dictionary.get_entry("变体"), None);
        assert_eq!(
            dictionary
                .get_entry("变")
                .expect("fallback character entry")
                .simplified,
            "变"
        );
    }

    #[test]
    fn when_entry_has_meanings_and_variant_reference_then_word_map_keeps_it() {
        let raw = parse_cedict(
            "逗 逗 [dou4] /to tease/brief pause at the end of a phrase (variant of 讀|读[dou4])/\n",
        );
        let dictionary = build_dictionary(raw);

        let entry = dictionary
            .get_entry("逗")
            .expect("entry with a variant sense should stay indexed");

        assert_eq!(entry.simplified, "逗");
        assert_eq!(entry.definitions.len(), 2);
    }

    #[test]
    fn when_every_definition_is_variant_reference_or_note_then_word_map_skips_entry() {
        let raw = parse_cedict(
            "㐅 㐅 [wu3] /old variant of 五[wu3]//\n㕻 㕻 [pou3] /variant of 咅[pou3]/also pr. [tou4]/\n",
        );
        let dictionary = build_dictionary(raw);

        assert!(!dictionary.word_map.contains_key("㐅"));
        assert!(!dictionary.word_map.contains_key("㕻"));
    }

    #[test]
    fn when_definition_contains_variant_phrase_inside_another_word_then_entry_is_not_variant() {
        let raw = parse_cedict("測試 测试 [ce4 shi4] /invariant of the baseline/\n");
        let dictionary = build_dictionary(raw);

        assert!(dictionary.word_map.contains_key("测试"));
    }

    #[test]
    fn when_duplicate_simplified_entries_exist_then_first_entry_fields_and_merged_definitions_are_used(
    ) {
        let dictionary = sample_dictionary();
        let entry = dictionary
            .word_map
            .get("中国")
            .expect("china should be indexed");

        assert_eq!(entry.traditional, "中國");
        assert_eq!(entry.pinyin, "zhōng guó");
        assert_eq!(entry.definitions.len(), 3);
        assert_eq!(entry.definitions[0].definition, "China");
        assert_eq!(
            entry.definitions[2].definition,
            "China (duplicate simplified entry)"
        );
    }

    #[test]
    fn when_looking_up_entries_then_fallback_characters_duplicates_and_order_are_expected() {
        let dictionary = sample_dictionary();

        let entries = dictionary.get_entries(["你好", "世界", "你好", "变体"]);

        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.simplified.as_str())
                .collect::<Vec<_>>(),
            vec!["你好", "世界", "变", "体"]
        );
        assert_eq!(
            dictionary.get_entry("你好").expect("word").simplified,
            "你好"
        );
        assert_eq!(dictionary.get_entry("你好世界"), None);
        assert_eq!(
            dictionary
                .get_entry("A见")
                .expect("single fallback character")
                .simplified,
            "见"
        );
    }

    #[test]
    fn when_queries_are_numeric_simplified_words_then_query_order_is_preserved() {
        let dictionary = sample_dictionary();
        let entries = dictionary.get_entries(["119", "88", "你"]);

        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.simplified.as_str())
                .collect::<Vec<_>>(),
            vec!["119", "88", "你"]
        );
    }

    #[test]
    fn when_searching_sample_fixture_then_results_match_expected_fixture() {
        let dictionary = sample_dictionary();
        let fixture: serde_json::Value =
            serde_json::from_str(SAMPLE_EXPECTED).expect("fixture JSON should parse");
        let searches = fixture["searches"]
            .as_array()
            .expect("fixture searches should be an array");

        for case in searches {
            let name = case["name"].as_str().expect("case name");
            let query = case["query"].as_str().expect("case query");
            let options: DictionarySearchOptions =
                serde_json::from_value(case["options"].clone()).expect("case options");
            let expected = case["results"].clone();
            let actual: Vec<serde_json::Value> = dictionary
                .search(query, &options)
                .iter()
                .map(without_id)
                .collect();

            assert_eq!(
                actual,
                expected.as_array().cloned().unwrap_or_default(),
                "case {name}"
            );
        }
    }

    #[test]
    fn when_searching_specific_default_dictionary_then_default_results_are_returned() {
        let dictionary = sample_dictionary();
        let all = dictionary.search("你好", &all_dictionaries_options());
        let specific = dictionary.search("你好", &specific_options(DEFAULT_DICTIONARY_ID));

        assert_eq!(specific, all);
        assert_eq!(specific.len(), 2);
    }

    #[test]
    fn when_dictionary_listing_is_requested_then_default_metadata_shape_is_returned() {
        let dictionary = sample_dictionary();
        let minimal = dictionary.minimal();

        assert_eq!(minimal.id, "default");
        assert_eq!(minimal.dictionary_type, DictionaryType::System);
        assert_eq!(minimal.name, "Default (CEDICT)");
        assert_eq!(minimal.word_count, 33);
        assert!(minimal.created_on.ends_with('Z'));
        assert!(minimal.modified_on.ends_with('Z'));
    }

    #[test]
    fn when_serializing_dictionary_types_then_renderer_field_names_are_used() {
        let json = serde_json::to_value(DictionaryMinimal {
            id: "default".to_string(),
            dictionary_type: DictionaryType::System,
            name: "Default (CEDICT)".to_string(),
            created_on: "2026-01-01T00:00:00.000Z".to_string(),
            modified_on: "2026-01-01T00:00:00.000Z".to_string(),
            word_count: 3,
        })
        .expect("minimal dictionary should serialize");

        assert_eq!(
            json,
            serde_json::json!({
                "id": "default",
                "type": "system",
                "name": "Default (CEDICT)",
                "createdOn": "2026-01-01T00:00:00.000Z",
                "modifiedOn": "2026-01-01T00:00:00.000Z",
                "wordCount": 3
            })
        );
        assert_eq!(
            serde_json::to_value(DictionaryEntry {
                id: "id".to_string(),
                traditional: "傳統".to_string(),
                simplified: "传统".to_string(),
                pinyin: "chuán tǒng".to_string(),
                definitions: vec![DictionaryDefinition {
                    definition: "see 你".to_string(),
                    source_dictionary_name: "Default (CEDICT)".to_string(),
                    dictionary_type: DictionaryType::System,
                    links: vec![DictionaryLink {
                        word: "你".to_string(),
                        start: 4
                    }],
                }],
            })
            .expect("entry should serialize")["definitions"][0],
            serde_json::json!({
                "definition": "see 你",
                "sourceDictionaryName": "Default (CEDICT)",
                "dictionaryType": "system",
                "links": [{ "word": "你", "start": 4 }]
            })
        );
    }

    #[test]
    fn when_serializing_local_dictionary_results_then_renderer_shapes_are_used() {
        let minimal = DictionaryMinimal {
            id: "local-favorites".to_string(),
            dictionary_type: DictionaryType::Custom,
            name: "My Words".to_string(),
            created_on: "2026-01-01T00:00:00.000Z".to_string(),
            modified_on: "2026-01-02T00:00:00.000Z".to_string(),
            word_count: 3,
        };
        let result = DictionaryEntryResult::status(DictionaryEntryStatus::Success);

        assert_eq!(
            serde_json::to_value(&minimal).expect("minimal should serialize"),
            serde_json::json!({
                "id": "local-favorites",
                "type": "custom",
                "name": "My Words",
                "createdOn": "2026-01-01T00:00:00.000Z",
                "modifiedOn": "2026-01-02T00:00:00.000Z",
                "wordCount": 3
            })
        );
        assert_eq!(
            serde_json::to_value(result).expect("result should serialize"),
            serde_json::json!({ "status": "success" })
        );
    }

    #[tokio::test]
    async fn when_segmenting_with_real_cedict_then_safe_chinese_text_splits_into_known_words() {
        // Arrange
        let temp = TestDirectory::new();
        let service = DictionaryService::new(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../public/cedict_ts.u8"),
            temp.path().join("dictionaries"),
        );

        // Act
        let tokens = service
            .segment_text("你好世界今天天气很好欢迎使用翻译工具")
            .await
            .expect("segmentation should succeed");

        // Assert
        assert_eq!(
            tokens,
            vec![
                "你好", "世界", "今天", "天气", "很", "好", "欢迎", "使用", "翻译", "工具"
            ]
        );
    }

    #[tokio::test]
    async fn when_segmenting_reported_sentence_then_mixed_variant_character_falls_back() {
        let temp = TestDirectory::new();
        let service = DictionaryService::new(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../public/cedict_ts.u8"),
            temp.path().join("dictionaries"),
        );
        let tokens = service
            .segment_text("这个时候就别逗斯露莎了啦")
            .await
            .expect("segmentation should succeed");
        let entries = service
            .entries_for_words(&tokens)
            .await
            .expect("lookup should succeed");
        let simplified: Vec<&str> = entries
            .iter()
            .map(|entry| entry.simplified.as_str())
            .collect();

        assert!(simplified.contains(&"逗"));
        assert!(simplified.contains(&"斯"));
    }

    #[test]
    fn when_real_cedict_entries_combine_meanings_and_variant_references_then_they_are_indexed() {
        let dictionary = real_dictionary();
        let queries = ["逗", "交", "份", "逼"];
        let expected: Vec<String> = queries.iter().map(|word| (*word).to_string()).collect();
        let indexed: Vec<String> = dictionary
            .get_entries(queries)
            .into_iter()
            .map(|entry| entry.simplified)
            .collect();

        assert_eq!(indexed, expected);
    }

    #[test]
    fn when_deserializing_entry_payload_then_camel_case_definitions_array_is_accepted() {
        let payload: CreateDictionaryEntryPayload = serde_json::from_value(serde_json::json!({
            "simplified": "天气很好",
            "traditional": "天氣很好",
            "pinyin": "tian1 qi4 hen3 hao3",
            "definitions": ["great weather", "nice day"]
        }))
        .expect("payload should deserialize");

        assert_eq!(
            payload.definitions,
            vec!["great weather".to_string(), "nice day".to_string()]
        );
    }

    #[test]
    fn when_real_cedict_is_loaded_then_word_count_and_queries_match_expected_results() {
        let dictionary = real_dictionary();
        let fixture: serde_json::Value =
            serde_json::from_str(REAL_EXPECTED).expect("real fixture JSON should parse");

        assert_eq!(
            dictionary.word_map.len() as u64,
            fixture["wordCount"].as_u64().expect("wordCount")
        );
        let searches = fixture["searches"]
            .as_array()
            .expect("fixture searches should be an array");
        for case in searches {
            let name = case["name"].as_str().expect("case name");
            let query = case["query"].as_str().expect("case query");
            let options: DictionarySearchOptions =
                serde_json::from_value(case["options"].clone()).expect("case options");
            let actual: Vec<serde_json::Value> = dictionary
                .search(query, &options)
                .iter()
                .map(|entry| {
                    serde_json::json!({
                        "simplified": entry.simplified,
                        "traditional": entry.traditional,
                        "pinyin": entry.pinyin,
                        "definitionCount": entry.definitions.len(),
                    })
                })
                .collect();

            assert_eq!(
                serde_json::Value::Array(actual),
                case["results"].clone(),
                "case {name}"
            );
        }
    }

    #[test]
    fn when_search_options_are_invalid_then_deserialization_rejects_them() {
        let bad_space = serde_json::from_value::<DictionarySearchOptions>(serde_json::json!({
            "space": "everywhere",
            "offset": 0,
            "limit": 10
        }));
        let negative_offset =
            serde_json::from_value::<DictionarySearchOptions>(serde_json::json!({
                "space": "all",
                "offset": -1,
                "limit": 10
            }));
        let missing_limit = serde_json::from_value::<DictionarySearchOptions>(serde_json::json!({
            "space": "all",
            "offset": 0
        }));

        assert!(bad_space.is_err());
        assert!(negative_offset.is_err());
        assert!(missing_limit.is_err());
    }

    #[test]
    fn when_dictionary_file_is_missing_then_error_names_the_file() {
        let path = fixture_path("missing-cedict.u8");

        let error = load_dictionary(&path)
            .err()
            .expect("missing file should fail");

        assert_eq!(
            error,
            format!("missing CEDICT dictionary file: {}", path.display())
        );
    }

    #[test]
    fn when_dictionary_file_has_no_valid_entries_then_error_reports_corrupt_file() {
        let path = fixture_path("dictionary_invalid.u8");

        let error = load_dictionary(&path)
            .err()
            .expect("invalid file should fail");

        assert_eq!(
            error,
            format!(
                "corrupt CEDICT dictionary file {}: no valid entries",
                path.display()
            )
        );
    }

    #[test]
    fn when_local_dictionary_file_is_corrupt_then_error_names_the_file() {
        let temp = TestDirectory::new();
        fs::create_dir_all(temp.path()).expect("temp directory should be created");
        let path = temp.path().join("broken.json");
        fs::write(&path, "{ broken").expect("corrupt file should be written");

        let error =
            local::parse_local_dictionary_file(&path).expect_err("corrupt file should fail");

        assert!(error.contains(&path.display().to_string()));
        assert!(error.contains("invalid local dictionary JSON"));
    }

    #[tokio::test]
    async fn when_service_loads_lazily_then_it_lists_searches_and_looks_up_entries() {
        let temp = TestDirectory::new();
        let service = test_service(temp.path().join("dictionaries"));

        let dictionaries = service
            .list_dictionaries()
            .await
            .expect("sample dictionary should load");
        let entries = service
            .search("hello", &all_dictionaries_options())
            .await
            .expect("search should succeed");
        let entry = service
            .entry_of_word("你好")
            .await
            .expect("lookup should succeed");

        assert_eq!(dictionaries[0].word_count, 33);
        assert_eq!(entries[0].simplified, "你好");
        assert_eq!(entry.expect("entry").simplified, "你好");
    }

    #[tokio::test]
    async fn when_service_is_loaded_by_concurrent_requests_then_both_succeed() {
        let temp = TestDirectory::new();
        let service = test_service(temp.path().join("dictionaries"));

        let (first, second) =
            tokio::join!(service.list_dictionaries(), service.list_dictionaries());

        assert_eq!(first.expect("first load"), second.expect("second load"));
    }

    #[tokio::test]
    async fn when_service_load_fails_then_every_command_returns_the_clear_error() {
        let temp = TestDirectory::new();
        let service = DictionaryService::new(
            fixture_path("missing-cedict.u8"),
            temp.path().join("dictionaries"),
        );

        let listing = service.list_dictionaries().await;
        let search = service.search("你好", &all_dictionaries_options()).await;
        let lookup = service.entry_of_word("你好").await;

        assert!(listing
            .as_ref()
            .is_err_and(|error| error.contains("missing CEDICT dictionary file")));
        assert!(search.is_err());
        assert!(lookup.is_err());
    }

    #[tokio::test]
    async fn when_local_dictionary_json_exists_then_listing_and_lookup_include_it() {
        // Arrange
        let temp = TestDirectory::new();
        let service = fixture_service_with_local(&temp);

        // Act
        let dictionaries = service.list_dictionaries().await.expect("list should load");
        let entry = service
            .entry_of_word("自定义词")
            .await
            .expect("lookup should succeed")
            .expect("local entry should exist");

        // Assert
        assert_eq!(dictionaries.len(), 2);
        assert_eq!(
            dictionaries[1],
            DictionaryMinimal {
                id: "local-favorites".to_string(),
                dictionary_type: DictionaryType::Custom,
                name: "My Words".to_string(),
                created_on: "2026-01-01T00:00:00.000Z".to_string(),
                modified_on: "2026-01-02T00:00:00.000Z".to_string(),
                word_count: 3,
            }
        );
        assert_eq!(entry.pinyin, "zì dìng yì cí");
    }

    #[tokio::test]
    async fn when_local_dictionary_overlaps_default_then_definitions_merge_with_custom_metadata() {
        // Arrange
        let temp = TestDirectory::new();
        let service = fixture_service_with_local(&temp);

        // Act
        let entry = service
            .entry_of_word("你好")
            .await
            .expect("lookup should succeed")
            .expect("entry should exist");
        let local_definition = entry
            .definitions
            .last()
            .expect("merged entry should have definitions");

        // Assert
        assert_eq!(entry.definitions.len(), 3);
        assert_eq!(local_definition.definition, "hello from local");
        assert_eq!(
            (
                local_definition.source_dictionary_name.as_str(),
                local_definition.dictionary_type
            ),
            ("My Words", DictionaryType::Custom)
        );
    }

    #[tokio::test]
    async fn when_local_dictionary_definitions_have_links_and_pinyin_then_they_are_processed() {
        // Arrange
        let temp = TestDirectory::new();
        let service = fixture_service_with_local(&temp);

        // Act
        let entry = service
            .entry_of_word("自定义词")
            .await
            .expect("lookup should succeed")
            .expect("local entry should exist");

        // Assert
        assert_eq!(entry.definitions.len(), 2);
        assert_eq!(entry.definitions[0].definition, "custom word 见 你 [nǐ]");
        assert_eq!(
            entry.definitions[0].links,
            vec![
                DictionaryLink {
                    word: "见".to_string(),
                    start: 12,
                },
                DictionaryLink {
                    word: "你".to_string(),
                    start: 14,
                },
            ]
        );
    }

    #[tokio::test]
    async fn when_local_dictionary_entries_are_variant_only_then_lookup_skips_them() {
        // Arrange
        let temp = TestDirectory::new();
        let service = fixture_service_with_local(&temp);

        // Act
        let entry = service
            .entry_of_word("变体")
            .await
            .expect("lookup should succeed");

        // Assert
        assert_eq!(entry, None);
    }

    #[tokio::test]
    async fn when_local_entry_has_meaning_and_variant_reference_then_lookup_returns_it() {
        let temp = TestDirectory::new();
        let service = test_service(temp.path().join("dictionaries"));
        let dictionary = service
            .create_dictionary(dictionary_payload("Words"))
            .await
            .expect("dictionary should be created");
        service
            .create_dictionary_entry(
                &dictionary.id,
                CreateDictionaryEntryPayload {
                    simplified: "逗斯".to_string(),
                    traditional: "逗斯".to_string(),
                    pinyin: "dou4 si1".to_string(),
                    definitions: vec![
                        "local meaning".to_string(),
                        "variant of 逗[dou4]".to_string(),
                    ],
                },
            )
            .await
            .expect("entry should be created");

        let entry = service
            .entry_of_word("逗斯")
            .await
            .expect("lookup should succeed")
            .expect("mixed local entry should be indexed");

        assert_eq!(entry.simplified, "逗斯");
        assert_eq!(entry.definitions[0].definition, "local meaning");
    }

    #[tokio::test]
    async fn when_local_dictionary_directory_contains_invalid_files_then_valid_files_still_load() {
        // Arrange
        let temp = TestDirectory::new();
        let dictionaries_dir = temp.path().join("dictionaries");
        fs::create_dir_all(&dictionaries_dir).expect("dictionary directory should be created");
        fs::copy(
            fixture_path("local_dictionary.json"),
            dictionaries_dir.join("local-favorites.json"),
        )
        .expect("local fixture should copy");
        fs::write(dictionaries_dir.join("corrupt.json"), "{ not json")
            .expect("corrupt file should be written");
        fs::write(
            dictionaries_dir.join("bad-date.json"),
            r#"{"id":"bad-date","name":"Bad","rawEntries":[],"createdOn":"not-a-date","modifiedOn":"2026-01-01T00:00:00Z"}"#,
        )
        .expect("invalid date file should be written");
        let service = test_service(dictionaries_dir);

        // Act
        let dictionaries = service.list_dictionaries().await.expect("list should load");

        // Assert
        assert_eq!(dictionaries.len(), 2);
        assert_eq!(dictionaries[1].id, "local-favorites");
    }

    #[tokio::test]
    async fn when_local_dictionary_directory_is_missing_then_service_creates_it() {
        // Arrange
        let temp = TestDirectory::new();
        let dictionaries_dir = temp.path().join("dictionaries");
        let service = test_service(dictionaries_dir.clone());

        // Act
        let dictionaries = service.list_dictionaries().await.expect("list should load");

        // Assert
        assert_eq!(dictionaries.len(), 1);
        assert!(dictionaries_dir.is_dir());
    }

    #[tokio::test]
    async fn when_creating_dictionary_then_uuid_dates_and_minimal_metadata_are_returned() {
        // Arrange
        let temp = TestDirectory::new();
        let service = test_service(temp.path().join("dictionaries"));
        let payload = dictionary_payload("Travel Words");

        // Act
        let created = service
            .create_dictionary(payload)
            .await
            .expect("create should succeed");

        // Assert
        assert!(Uuid::parse_str(&created.id).is_ok());
        assert_eq!(
            (
                created.dictionary_type,
                created.name.as_str(),
                created.word_count
            ),
            (DictionaryType::Custom, "Travel Words", 0)
        );
        assert_eq!(created.created_on, created.modified_on);
    }

    #[tokio::test]
    async fn when_creating_dictionary_then_pretty_json_file_reloads_with_same_metadata() {
        // Arrange
        let temp = TestDirectory::new();
        let dictionaries_dir = temp.path().join("dictionaries");
        let service = test_service(dictionaries_dir.clone());

        // Act
        let created = service
            .create_dictionary(dictionary_payload("Travel Words"))
            .await
            .expect("create should succeed");
        let path = local::dictionary_file_path(&dictionaries_dir, &created.id);
        let text = fs::read_to_string(&path).expect("dictionary file should exist");
        let value: serde_json::Value = serde_json::from_str(&text).expect("file should be JSON");
        let reloaded = test_service(dictionaries_dir)
            .list_dictionaries()
            .await
            .expect("reload should succeed");

        // Assert
        assert!(text.starts_with("{\n  \"id\""));
        assert_eq!(value["rawEntries"], serde_json::json!([]));
        assert_eq!(reloaded[1], created);
    }

    #[tokio::test]
    async fn when_creating_dictionary_with_empty_name_then_command_returns_an_error() {
        // Arrange
        let temp = TestDirectory::new();
        let service = test_service(temp.path().join("dictionaries"));

        // Act
        let error = service
            .create_dictionary(CreateDictionaryPayload {
                name: "  ".to_string(),
                url: None,
            })
            .await
            .expect_err("empty names should be rejected");

        // Assert
        assert_eq!(error, "dictionary name must not be empty");
    }

    #[tokio::test]
    async fn when_updating_dictionary_then_timestamp_and_entry_source_name_update() {
        // Arrange
        let temp = TestDirectory::new();
        let service = test_service(temp.path().join("dictionaries"));
        let created = service
            .create_dictionary(dictionary_payload("Old Name"))
            .await
            .expect("create should succeed");
        service
            .create_dictionary_entry(&created.id, entry_payload("天气很好"))
            .await
            .expect("entry create should succeed");

        // Act
        let updated = service
            .update_dictionary(UpdateDictionaryPayload {
                id: created.id.clone(),
                name: "New Name".to_string(),
                url: Some("https://example.com/new".to_string()),
            })
            .await
            .expect("update should succeed");
        let entry = service
            .entry_of_word("天气很好")
            .await
            .expect("lookup should succeed")
            .expect("entry should exist");

        // Assert
        assert_eq!(updated.name, "New Name");
        assert!(updated.modified_on > created.modified_on);
        assert_eq!(entry.definitions[0].source_dictionary_name, "New Name");
    }

    #[tokio::test]
    async fn when_deleting_dictionary_then_file_and_reloaded_entry_are_removed() {
        // Arrange
        let temp = TestDirectory::new();
        let dictionaries_dir = temp.path().join("dictionaries");
        let service = test_service(dictionaries_dir.clone());
        let created = service
            .create_dictionary(dictionary_payload("Temporary Words"))
            .await
            .expect("create should succeed");
        let path = local::dictionary_file_path(&dictionaries_dir, &created.id);

        // Act
        service
            .delete_dictionary(&created.id)
            .await
            .expect("delete should succeed");
        let dictionaries = service
            .list_dictionaries()
            .await
            .expect("list should succeed");
        let reloaded = test_service(dictionaries_dir)
            .list_dictionaries()
            .await
            .expect("reload should succeed");

        // Assert
        assert_eq!(dictionaries.len(), 1);
        assert!(!path.exists());
        assert_eq!(reloaded.len(), 1);
    }

    #[tokio::test]
    async fn when_updating_or_deleting_unknown_dictionary_then_commands_return_errors() {
        // Arrange
        let temp = TestDirectory::new();
        let service = test_service(temp.path().join("dictionaries"));

        // Act
        let update = service
            .update_dictionary(UpdateDictionaryPayload {
                id: "missing".to_string(),
                name: "Name".to_string(),
                url: None,
            })
            .await;
        let delete = service.delete_dictionary("missing").await;

        // Assert
        assert_eq!(
            update,
            Err("local dictionary not found: missing".to_string())
        );
        assert_eq!(
            delete,
            Err("local dictionary not found: missing".to_string())
        );
    }

    #[tokio::test]
    async fn when_creating_entries_then_success_duplicate_and_invalid_statuses_are_reported() {
        // Arrange
        let temp = TestDirectory::new();
        let service = test_service(temp.path().join("dictionaries"));
        let dictionary = service
            .create_dictionary(dictionary_payload("Words"))
            .await
            .expect("create should succeed");

        // Act
        let first = service
            .create_dictionary_entry(&dictionary.id, entry_payload("天气很好"))
            .await
            .expect("create entry should succeed");
        let duplicate = service
            .create_dictionary_entry(&dictionary.id, entry_payload("天气很好"))
            .await
            .expect("duplicate create should return a status");
        let invalid = service
            .create_dictionary_entry(
                &dictionary.id,
                CreateDictionaryEntryPayload {
                    simplified: " ".to_string(),
                    ..entry_payload("天气很好")
                },
            )
            .await
            .expect("invalid create should return a status");

        // Assert
        assert_eq!(first.status, DictionaryEntryStatus::Success);
        assert_eq!(duplicate.status, DictionaryEntryStatus::Duplicate);
        assert_eq!(invalid.status, DictionaryEntryStatus::Error);
    }

    #[tokio::test]
    async fn when_creating_entry_in_missing_dictionary_then_error_status_is_returned() {
        // Arrange
        let temp = TestDirectory::new();
        let service = test_service(temp.path().join("dictionaries"));

        // Act
        let result = service
            .create_dictionary_entry("missing", entry_payload("新词"))
            .await
            .expect("missing dictionary should return a status");

        // Assert
        assert_eq!(result.status, DictionaryEntryStatus::Error);
    }

    #[tokio::test]
    async fn when_entry_is_created_then_uuid_file_and_reloaded_search_match() {
        // Arrange
        let temp = TestDirectory::new();
        let dictionaries_dir = temp.path().join("dictionaries");
        let service = test_service(dictionaries_dir.clone());
        let dictionary = service
            .create_dictionary(dictionary_payload("Words"))
            .await
            .expect("create should succeed");
        service
            .create_dictionary_entry(&dictionary.id, entry_payload("天气很好"))
            .await
            .expect("entry create should succeed");

        // Act
        let entry = service
            .entry_of_word("天气很好")
            .await
            .expect("lookup should succeed")
            .expect("entry should exist");
        let file: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(local::dictionary_file_path(
                &dictionaries_dir,
                &dictionary.id,
            ))
            .expect("file should exist"),
        )
        .expect("file should be JSON");
        let reloaded = test_service(dictionaries_dir)
            .search("天气很好", &specific_options(&dictionary.id))
            .await
            .expect("search should succeed");

        // Assert
        assert!(Uuid::parse_str(&entry.id).is_ok());
        assert_eq!(file["rawEntries"][0]["id"], entry.id);
        assert_eq!(reloaded, vec![entry]);
    }

    #[tokio::test]
    async fn when_updating_entry_then_success_duplicate_and_missing_statuses_are_reported() {
        // Arrange
        let temp = TestDirectory::new();
        let service = test_service(temp.path().join("dictionaries"));
        let dictionary = service
            .create_dictionary(dictionary_payload("Words"))
            .await
            .expect("create should succeed");
        service
            .create_dictionary_entry(&dictionary.id, entry_payload("天气很好"))
            .await
            .expect("first entry should be created");
        service
            .create_dictionary_entry(&dictionary.id, entry_payload("你好世界"))
            .await
            .expect("second entry should be created");
        let entry = service
            .entry_of_word("天气很好")
            .await
            .expect("lookup should succeed")
            .expect("entry should exist");

        // Act
        let updated = service
            .update_dictionary_entry(&dictionary.id, &entry.id, entry_payload("天气真好"))
            .await
            .expect("update should return a status");
        let duplicate = service
            .update_dictionary_entry(&dictionary.id, &entry.id, entry_payload("你好世界"))
            .await
            .expect("duplicate update should return a status");
        let missing = service
            .update_dictionary_entry(&dictionary.id, "missing", entry_payload("新词"))
            .await
            .expect("missing update should return a status");

        // Assert
        assert_eq!(updated.status, DictionaryEntryStatus::Success);
        assert_eq!(duplicate.status, DictionaryEntryStatus::Duplicate);
        assert_eq!(missing.status, DictionaryEntryStatus::Error);
    }

    #[tokio::test]
    async fn when_entry_is_updated_then_old_word_is_removed_and_new_word_is_searchable() {
        // Arrange
        let temp = TestDirectory::new();
        let service = test_service(temp.path().join("dictionaries"));
        let dictionary = service
            .create_dictionary(dictionary_payload("Words"))
            .await
            .expect("create should succeed");
        service
            .create_dictionary_entry(&dictionary.id, entry_payload("天气很好"))
            .await
            .expect("entry should be created");
        let entry = service
            .entry_of_word("天气很好")
            .await
            .expect("lookup should succeed")
            .expect("entry should exist");

        // Act
        service
            .update_dictionary_entry(&dictionary.id, &entry.id, entry_payload("天气真好"))
            .await
            .expect("update should succeed");
        let entries = service
            .search(
                "",
                &DictionarySearchOptions {
                    space: DictionarySearchSpace::Specific,
                    dictionary_id: Some(dictionary.id.clone()),
                    offset: 0,
                    limit: 10,
                },
            )
            .await
            .expect("search should succeed");
        let new_entry = service
            .entry_of_word("天气真好")
            .await
            .expect("lookup should succeed")
            .expect("updated entry should exist");

        // Assert
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.simplified.as_str())
                .collect::<Vec<_>>(),
            vec!["天气真好"]
        );
        assert_eq!(new_entry.id, entry.id);
    }

    #[tokio::test]
    async fn when_entry_is_deleted_then_lookup_file_and_reloaded_search_are_empty() {
        // Arrange
        let temp = TestDirectory::new();
        let dictionaries_dir = temp.path().join("dictionaries");
        let service = test_service(dictionaries_dir.clone());
        let dictionary = service
            .create_dictionary(dictionary_payload("Words"))
            .await
            .expect("create should succeed");
        service
            .create_dictionary_entry(&dictionary.id, entry_payload("天气很好"))
            .await
            .expect("entry should be created");
        let entry = service
            .entry_of_word("天气很好")
            .await
            .expect("lookup should succeed")
            .expect("entry should exist");

        // Act
        service
            .delete_dictionary_entry(&dictionary.id, &entry.id)
            .await
            .expect("delete should succeed");
        let entries = service
            .search("", &specific_options(&dictionary.id))
            .await
            .expect("search should succeed");
        let reloaded = test_service(dictionaries_dir)
            .search("", &specific_options(&dictionary.id))
            .await
            .expect("search should succeed");
        let file: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(local::dictionary_file_path(
                &temp.path().join("dictionaries"),
                &dictionary.id,
            ))
            .expect("file should exist"),
        )
        .expect("file should be JSON");

        // Assert
        assert!(entries.is_empty());
        assert!(reloaded.is_empty());
        assert_eq!(file["rawEntries"], serde_json::json!([]));
    }

    #[tokio::test]
    async fn when_deleting_unknown_entry_then_command_returns_an_error() {
        // Arrange
        let temp = TestDirectory::new();
        let service = test_service(temp.path().join("dictionaries"));
        let dictionary = service
            .create_dictionary(dictionary_payload("Words"))
            .await
            .expect("create should succeed");

        // Act
        let missing_entry = service
            .delete_dictionary_entry(&dictionary.id, "missing")
            .await;
        let missing_dictionary = service.delete_dictionary_entry("missing", "missing").await;

        // Assert
        assert_eq!(
            missing_entry,
            Err("dictionary entry not found: missing".to_string())
        );
        assert_eq!(
            missing_dictionary,
            Err("local dictionary not found: missing".to_string())
        );
    }

    #[tokio::test]
    async fn when_searching_all_dictionaries_then_results_merge_default_and_local_definitions() {
        // Arrange
        let temp = TestDirectory::new();
        let service = fixture_service_with_local(&temp);

        // Act
        let results = service
            .search("你好", &all_dictionaries_options())
            .await
            .expect("search should succeed");
        let local_definition = results[0]
            .definitions
            .last()
            .expect("merged entry should have definitions");

        // Assert
        assert_eq!(results[0].definitions.len(), 3);
        assert_eq!(local_definition.source_dictionary_name, "My Words");
        assert_eq!(local_definition.dictionary_type, DictionaryType::Custom);
    }

    #[tokio::test]
    async fn when_searching_specific_local_dictionary_then_only_local_results_are_returned() {
        // Arrange
        let temp = TestDirectory::new();
        let service = fixture_service_with_local(&temp);

        // Act
        let results = service
            .search("你好", &specific_options("local-favorites"))
            .await
            .expect("search should succeed");
        let unknown = service
            .search("你好", &specific_options("missing"))
            .await
            .expect("unknown dictionary search should succeed");

        // Assert
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].definitions.len(), 1);
        assert!(unknown.is_empty());
    }

    #[tokio::test]
    async fn when_searching_empty_query_then_selected_dictionary_entries_are_listed_and_paginated()
    {
        // Arrange
        let temp = TestDirectory::new();
        let service = fixture_service_with_local(&temp);

        // Act
        let all = service
            .search("", &specific_options("local-favorites"))
            .await
            .expect("search should succeed");
        let page = service
            .search(
                "",
                &DictionarySearchOptions {
                    space: DictionarySearchSpace::Specific,
                    dictionary_id: Some("local-favorites".to_string()),
                    offset: 1,
                    limit: 1,
                },
            )
            .await
            .expect("paged search should succeed");

        // Assert
        assert_eq!(
            all.iter()
                .map(|entry| entry.simplified.as_str())
                .collect::<Vec<_>>(),
            vec!["天气很好", "你好", "自定义词"]
        );
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].simplified, "你好");
    }
}
