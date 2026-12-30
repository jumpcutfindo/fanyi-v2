//! Read-only CEDICT dictionary core for Tauri S2-7: CEDICT loading, pinyin
//! conversion, definition links, entry lookup, and Fuse-compatible search.
//! Local dictionaries and OCR integration belong to S2-8.

mod pinyin;
mod search;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

use search::SearchDocument;

pub const DEFAULT_DICTIONARY_ID: &str = "default";
pub const DEFAULT_DICTIONARY_NAME: &str = "Default (CEDICT)";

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

#[derive(Debug, Clone)]
struct RawEntry {
    id: String,
    traditional: String,
    simplified: String,
    pinyin: String,
    definitions: String,
}

struct LoadedDictionary {
    created_on: String,
    modified_on: String,
    word_map: HashMap<String, DictionaryEntry>,
    raw_simplified: Vec<String>,
    search_documents: Vec<SearchDocument>,
}

impl LoadedDictionary {
    fn minimal(&self) -> DictionaryMinimal {
        DictionaryMinimal {
            id: DEFAULT_DICTIONARY_ID.to_string(),
            dictionary_type: DictionaryType::System,
            name: DEFAULT_DICTIONARY_NAME.to_string(),
            created_on: self.created_on.clone(),
            modified_on: self.modified_on.clone(),
            word_count: self.word_map.len(),
        }
    }

    fn append_entry(
        &self,
        entries: &mut HashMap<String, DictionaryEntry>,
        insertion_order: &mut Vec<String>,
        query: &str,
    ) -> bool {
        let Some(source) = self.word_map.get(query) else {
            return false;
        };
        if let Some(existing) = entries.get_mut(query) {
            existing
                .definitions
                .extend(source.definitions.iter().cloned());
        } else {
            entries.insert(query.to_string(), source.clone());
            insertion_order.push(query.to_string());
        }
        true
    }

    fn get_entries<'a>(&self, queries: impl IntoIterator<Item = &'a str>) -> Vec<DictionaryEntry> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut entries: HashMap<String, DictionaryEntry> = HashMap::new();
        let mut insertion_order: Vec<String> = Vec::new();

        for query in queries {
            if !seen.insert(query) {
                continue;
            }
            if self.append_entry(&mut entries, &mut insertion_order, query) {
                continue;
            }
            for character in query.chars() {
                let single = character.to_string();
                self.append_entry(&mut entries, &mut insertion_order, &single);
            }
        }

        // JS object enumeration puts canonical array-index keys first in
        // numeric order, then the remaining string keys in insertion order.
        let mut numeric_keys: Vec<(u32, String)> = Vec::new();
        let mut string_keys: Vec<String> = Vec::new();
        for key in &insertion_order {
            if let Some(index) = array_index_key(key) {
                numeric_keys.push((index, key.clone()));
            } else {
                string_keys.push(key.clone());
            }
        }
        numeric_keys.sort_by_key(|(index, _)| *index);

        let mut ordered = Vec::with_capacity(entries.len());
        for (_, key) in numeric_keys {
            ordered.push(
                entries
                    .remove(&key)
                    .expect("numeric entry key came from the entry map"),
            );
        }
        for key in string_keys {
            ordered.push(
                entries
                    .remove(&key)
                    .expect("string entry key came from the entry map"),
            );
        }
        ordered
    }

    fn get_entry(&self, query: &str) -> Option<DictionaryEntry> {
        let matches = self.get_entries(std::iter::once(query));
        if matches.len() == 1 {
            matches.into_iter().next()
        } else {
            None
        }
    }

    fn selects_default(&self, options: &DictionarySearchOptions) -> bool {
        match options.space {
            DictionarySearchSpace::All => true,
            DictionarySearchSpace::Specific => matches!(
                options.dictionary_id.as_deref(),
                None | Some("") | Some(DEFAULT_DICTIONARY_ID)
            ),
        }
    }

    fn search(&self, query: &str, options: &DictionarySearchOptions) -> Vec<DictionaryEntry> {
        if !self.selects_default(options) || self.raw_simplified.is_empty() {
            return Vec::new();
        }

        let entries = if query.is_empty() {
            let queries = self.raw_simplified.iter().map(String::as_str);
            self.get_entries(queries)
        } else {
            let indices = search::search_documents(query, &self.search_documents);
            let queries = indices
                .into_iter()
                .map(|index| self.raw_simplified[index].as_str());
            self.get_entries(queries)
        };

        let start = options.offset.min(entries.len());
        let end = start.saturating_add(options.limit).min(entries.len());
        entries[start..end].to_vec()
    }
}

impl DictionaryService {
    pub async fn list_dictionaries(&self) -> Result<Vec<DictionaryMinimal>, String> {
        let dictionary = self.ensure_loaded().await?;
        Ok(vec![dictionary.minimal()])
    }

    pub async fn search(
        &self,
        query: &str,
        options: &DictionarySearchOptions,
    ) -> Result<Vec<DictionaryEntry>, String> {
        let dictionary = self.ensure_loaded().await?;
        Ok(dictionary.search(query, options))
    }

    pub async fn entry_of_word(&self, word: &str) -> Result<Option<DictionaryEntry>, String> {
        let dictionary = self.ensure_loaded().await?;
        Ok(dictionary.get_entry(word))
    }
}

struct ServiceInner {
    path: PathBuf,
    cache: Mutex<Option<Result<Arc<LoadedDictionary>, String>>>,
    init_gate: tokio::sync::Mutex<()>,
}

/// Managed dictionary service. Loading happens on first use (or in a spawned
/// background task) so Tauri startup is never blocked by parsing CEDICT.
#[derive(Clone)]
pub struct DictionaryService {
    inner: Arc<ServiceInner>,
}

impl DictionaryService {
    pub fn new(path: PathBuf) -> Self {
        Self {
            inner: Arc::new(ServiceInner {
                path,
                cache: Mutex::new(None),
                init_gate: tokio::sync::Mutex::new(()),
            }),
        }
    }

    /// Starts loading CEDICT without blocking shutdown or setup; failures are
    /// logged and still returned by the first command that needs the data.
    pub fn start_background_init(&self) {
        let service = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(error) = service.ensure_loaded().await {
                eprintln!("dictionary service failed to initialize: {error}");
            }
        });
    }

    async fn ensure_loaded(&self) -> Result<Arc<LoadedDictionary>, String> {
        if let Some(cached) = self.cached() {
            return cached;
        }

        let _gate = self.inner.init_gate.lock().await;
        if let Some(cached) = self.cached() {
            return cached;
        }

        let path = self.inner.path.clone();
        let result = match tokio::task::spawn_blocking(move || load_dictionary(&path)).await {
            Ok(Ok(dictionary)) => Ok(Arc::new(dictionary)),
            Ok(Err(error)) => Err(error),
            Err(error) => Err(format!("dictionary initialization task failed: {error}")),
        };
        let mut cache = self
            .inner
            .cache
            .lock()
            .expect("dictionary cache lock poisoned");
        *cache = Some(result.clone());
        result
    }

    fn cached(&self) -> Option<Result<Arc<LoadedDictionary>, String>> {
        self.inner
            .cache
            .lock()
            .expect("dictionary cache lock poisoned")
            .clone()
    }
}

/// Builds the managed dictionary service and resolves the CEDICT location:
/// manifest `../public` in dev, `resource_dir()/cedict_ts.u8` in production.
pub fn create_service(app: &AppHandle) -> Result<DictionaryService, String> {
    let path = if tauri::is_dev() {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../public/cedict_ts.u8")
    } else {
        app.path()
            .resource_dir()
            .map_err(|error| format!("failed to resolve the resource directory: {error}"))?
            .join("cedict_ts.u8")
    };
    Ok(DictionaryService::new(path))
}

fn load_dictionary(path: &Path) -> Result<LoadedDictionary, String> {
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

fn parse_cedict(text: &str) -> Vec<RawEntry> {
    let mut entries = Vec::new();
    for line in text.split('\n') {
        if let Some((traditional, simplified, pinyin, definitions)) = parse_cedict_line(line) {
            entries.push(RawEntry {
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

/// Parses one CC-CEDICT line with the same field rules as the Electron
/// `/^(?<traditional>\S+)\s+(?<simplified>\S+)\s+\[(?<pinyin>[^\]]+)\]\s+\/(?<definitions>.*)\/\s*$/`
/// regex. Malformed lines and comment headers return `None`.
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

fn build_dictionary(raw_entries: Vec<RawEntry>) -> LoadedDictionary {
    let timestamp = current_iso8601();
    let mut word_map: HashMap<String, DictionaryEntry> = HashMap::new();
    let mut raw_simplified = Vec::with_capacity(raw_entries.len());
    let mut search_documents = Vec::with_capacity(raw_entries.len());

    for raw in raw_entries {
        let RawEntry {
            id,
            traditional,
            simplified,
            pinyin,
            definitions,
        } = raw;
        let is_variant = definitions.contains("variant of");
        let (converted_pinyin, converted_definitions) = if is_variant {
            (pinyin, definitions)
        } else {
            let converted_pinyin = pinyin::convert_num_to_symbol(&pinyin.to_lowercase());
            let converted_definitions = convert_definition_pinyin(&definitions);
            let processed: Vec<DictionaryDefinition> = converted_definitions
                .split('/')
                .map(|definition| DictionaryDefinition {
                    definition: definition.to_string(),
                    source_dictionary_name: DEFAULT_DICTIONARY_NAME.to_string(),
                    dictionary_type: DictionaryType::System,
                    links: definition_links(definition),
                })
                .collect();

            if let Some(existing) = word_map.get_mut(&simplified) {
                existing.definitions.extend(processed);
            } else {
                word_map.insert(
                    simplified.clone(),
                    DictionaryEntry {
                        id,
                        traditional: traditional.clone(),
                        simplified: simplified.clone(),
                        pinyin: converted_pinyin.clone(),
                        definitions: processed,
                    },
                );
            }
            (converted_pinyin, converted_definitions)
        };

        search_documents.push(SearchDocument::new([
            &traditional,
            &simplified,
            &converted_pinyin,
            &converted_definitions,
        ]));
        raw_simplified.push(simplified);
    }

    LoadedDictionary {
        created_on: timestamp.clone(),
        modified_on: timestamp,
        word_map,
        raw_simplified,
        search_documents,
    }
}

/// Applies the Electron definition pinyin pass: only tokens inside `[...]`
/// are candidates, and each matched `[a-z]+[1-4]` token is replaced by its
/// converted form (first literal occurrence) in the current definitions text.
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

/// Matches JS `/\[(.*?)\]/g` on a single line (non-overlapping brackets).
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

/// Matches JS `/[a-z]+[1-4]/gi` over an ASCII pinyin context.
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

/// CJK Unified Ideograph runs (`[\u4E00-\u9FFF]+`) with JS UTF-16 offsets.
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

/// JS canonical array-index property names (`0`..`2^32 - 2`, no leading zeros).
fn array_index_key(key: &str) -> Option<u32> {
    if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if key.len() > 1 && key.starts_with('0') {
        return None;
    }
    let value: u32 = key.parse().ok()?;
    if value == u32::MAX {
        None
    } else {
        Some(value)
    }
}

fn current_iso8601() -> String {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = duration.as_secs();
    let days = (seconds / 86_400) as i64;
    let seconds_of_day = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3600;
    let minute = (seconds_of_day % 3600) / 60;
    let second = seconds_of_day % 60;
    let millis = duration.subsec_millis();
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Converts days since 1970-01-01 to a proleptic Gregorian date.
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let shifted = days_since_epoch + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = (shifted - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    const SAMPLE_CEDICT: &str = include_str!("../../../tests/fixtures/dictionary_sample.u8");
    const SAMPLE_PARITY: &str =
        include_str!("../../../tests/fixtures/dictionary_sample_parity.json");
    const REAL_PARITY: &str = include_str!("../../../tests/fixtures/dictionary_real_parity.json");

    fn sample_dictionary() -> LoadedDictionary {
        build_dictionary(parse_cedict(SAMPLE_CEDICT))
    }

    fn fixture_path(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    fn real_dictionary() -> &'static LoadedDictionary {
        static REAL: OnceLock<LoadedDictionary> = OnceLock::new();
        REAL.get_or_init(|| {
            load_dictionary(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../public/cedict_ts.u8"))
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
    fn when_parsing_entries_then_electron_pinyin_and_definition_conversion_is_preserved() {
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
    fn when_entry_definitions_contain_cjk_runs_then_links_match_electron_utf16_offsets() {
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
    fn when_looking_up_entries_then_fallback_characters_duplicates_and_order_match_electron() {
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
    fn when_queries_are_numeric_simplified_words_then_js_object_key_order_is_used() {
        let dictionary = sample_dictionary();
        let entries = dictionary.get_entries(["119", "88", "你"]);

        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.simplified.as_str())
                .collect::<Vec<_>>(),
            vec!["88", "119", "你"]
        );
    }

    #[test]
    fn when_searching_sample_fixture_then_results_match_electron_parity_fixture() {
        let dictionary = sample_dictionary();
        let fixture: serde_json::Value =
            serde_json::from_str(SAMPLE_PARITY).expect("fixture JSON should parse");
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
        let all = dictionary.search(
            "你好",
            &DictionarySearchOptions {
                space: DictionarySearchSpace::All,
                dictionary_id: None,
                offset: 0,
                limit: 10,
            },
        );
        let specific = dictionary.search(
            "你好",
            &DictionarySearchOptions {
                space: DictionarySearchSpace::Specific,
                dictionary_id: Some(DEFAULT_DICTIONARY_ID.to_string()),
                offset: 0,
                limit: 10,
            },
        );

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
    fn when_real_cedict_is_loaded_then_word_count_and_parity_queries_match_electron() {
        let dictionary = real_dictionary();
        let fixture: serde_json::Value =
            serde_json::from_str(REAL_PARITY).expect("real fixture JSON should parse");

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

    #[tokio::test]
    async fn when_service_loads_lazily_then_it_lists_searches_and_looks_up_entries() {
        let service = DictionaryService::new(fixture_path("dictionary_sample.u8"));

        let dictionaries = service
            .list_dictionaries()
            .await
            .expect("sample dictionary should load");
        let entries = service
            .search(
                "hello",
                &DictionarySearchOptions {
                    space: DictionarySearchSpace::All,
                    dictionary_id: None,
                    offset: 0,
                    limit: 5,
                },
            )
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
        let service = DictionaryService::new(fixture_path("dictionary_sample.u8"));

        let (first, second) =
            tokio::join!(service.list_dictionaries(), service.list_dictionaries());

        assert_eq!(first.expect("first load"), second.expect("second load"));
    }

    #[tokio::test]
    async fn when_service_load_fails_then_every_command_returns_the_clear_error() {
        let service = DictionaryService::new(fixture_path("missing-cedict.u8"));

        let listing = service.list_dictionaries().await;
        let search = service
            .search(
                "你好",
                &DictionarySearchOptions {
                    space: DictionarySearchSpace::All,
                    dictionary_id: None,
                    offset: 0,
                    limit: 10,
                },
            )
            .await;
        let lookup = service.entry_of_word("你好").await;

        assert!(listing
            .as_ref()
            .is_err_and(|error| error.contains("missing CEDICT dictionary file")));
        assert!(search.is_err());
        assert!(lookup.is_err());
    }

    #[test]
    fn when_converting_known_days_then_civil_dates_match_gregorian_calendar() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }
}
