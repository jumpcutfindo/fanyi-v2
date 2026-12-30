//! Port of the Fuse.js 7.1.0 search used by the Electron dictionary service:
//! four equally weighted string keys, Bitap fuzzy matching with threshold 0.2,
//! `location: 0`, `distance: 600`, `ignoreDiacritics: true`, and field-length
//! norm scoring. See `docs/adr/0003-dictionary-in-rust.md` for the scoring
//! behavior and accepted differences.

use std::collections::HashMap;

use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

const KEY_COUNT: f64 = 4.0;
const KEY_WEIGHT: f64 = 1.0 / KEY_COUNT;
const LOCATION: usize = 0;
const DISTANCE: f64 = 600.0;
const THRESHOLD: f64 = 0.2;
const MAX_BITS: usize = 32;
const MIN_SCORE: f64 = 0.001;

/// One indexed field after lowercasing and diacritic stripping.
#[derive(Debug, Clone)]
pub(super) struct SearchField {
    normalized: Vec<u16>,
    norm: f64,
}

/// A dictionary row's four searchable fields in Fuse key order:
/// traditional, simplified, pinyin, definitions.
#[derive(Debug, Clone)]
pub(super) struct SearchDocument {
    fields: [Option<SearchField>; 4],
}

impl SearchField {
    fn new(value: &str) -> Option<Self> {
        if value.trim().is_empty() {
            return None;
        }
        Some(Self {
            normalized: normalize_for_search(value).encode_utf16().collect(),
            norm: field_norm(value),
        })
    }
}

impl SearchDocument {
    pub(super) fn new(fields: [&str; 4]) -> Self {
        Self {
            fields: fields.map(SearchField::new),
        }
    }
}

/// Matches Fuse's `stripDiacritics` and case folding for search input.
pub(super) fn normalize_for_search(value: &str) -> String {
    value
        .to_lowercase()
        .nfd()
        .filter(|character| !is_combining_mark(*character))
        .collect()
}

/// Fuse's field-length norm: `1 / sqrt(number of space-delimited tokens)`.
fn field_norm(value: &str) -> f64 {
    let token_count = value.split(' ').filter(|token| !token.is_empty()).count();
    let norm = 1.0 / (token_count as f64).sqrt();
    (norm * 1000.0).round() / 1000.0
}

/// Returns matching document indices ordered by ascending Fuse score, with
/// ties kept in original document order.
pub(super) fn search_documents(query: &str, documents: &[SearchDocument]) -> Vec<usize> {
    let matcher = BitapSearch::new(query);
    let mut workspace = SearchWorkspace::default();
    let mut results: Vec<(usize, f64)> = Vec::new();

    for (index, document) in documents.iter().enumerate() {
        let mut matched = false;
        let mut total_score = 1.0_f64;
        for field in document.fields.iter().flatten() {
            let (is_match, score) = matcher.search_in(&field.normalized, &mut workspace);
            if is_match {
                matched = true;
                let base = if score == 0.0 { f64::EPSILON } else { score };
                total_score *= base.powf(KEY_WEIGHT * field.norm);
            }
        }
        if matched {
            results.push((index, total_score));
        }
    }

    results.sort_by(|left, right| left.1.total_cmp(&right.1));
    results.into_iter().map(|(index, _)| index).collect()
}

#[derive(Debug, Default)]
struct SearchWorkspace {
    last_bits: Vec<u32>,
    bits: Vec<u32>,
}

struct BitapChunk {
    pattern: Vec<u16>,
    alphabet: HashMap<u16, u32>,
    start_index: usize,
}

struct BitapSearch {
    pattern: Vec<u16>,
    chunks: Vec<BitapChunk>,
}

impl BitapSearch {
    fn new(pattern: &str) -> Self {
        let normalized = normalize_for_search(pattern);
        let pattern: Vec<u16> = normalized.encode_utf16().collect();
        let mut chunks = Vec::new();

        if !pattern.is_empty() {
            let length = pattern.len();
            if length > MAX_BITS {
                let remainder = length % MAX_BITS;
                let end = length - remainder;
                let mut start = 0;
                while start < end {
                    chunks.push(build_chunk(&pattern[start..start + MAX_BITS], start));
                    start += MAX_BITS;
                }
                if remainder != 0 {
                    let chunk_start = length - MAX_BITS;
                    chunks.push(build_chunk(&pattern[chunk_start..], chunk_start));
                }
            } else {
                chunks.push(build_chunk(&pattern, 0));
            }
        }

        Self { pattern, chunks }
    }

    fn search_in(&self, text: &[u16], workspace: &mut SearchWorkspace) -> (bool, f64) {
        if self.pattern == text {
            return (true, 0.0);
        }
        if self.chunks.is_empty() {
            return (false, 1.0);
        }

        let SearchWorkspace { last_bits, bits } = workspace;
        let mut has_match = false;
        let mut total_score = 0.0;

        for chunk in &self.chunks {
            let (is_match, score) =
                search_chunk(text, chunk, LOCATION + chunk.start_index, last_bits, bits);
            if is_match {
                has_match = true;
            }
            total_score += score;
        }

        if has_match {
            (true, total_score / self.chunks.len() as f64)
        } else {
            (false, 1.0)
        }
    }
}

fn build_chunk(pattern: &[u16], start_index: usize) -> BitapChunk {
    let mut alphabet = HashMap::new();
    let length = pattern.len();
    for (index, character) in pattern.iter().enumerate() {
        let bit = 1_u32 << (length - index - 1);
        *alphabet.entry(*character).or_insert(0) |= bit;
    }
    BitapChunk {
        pattern: pattern.to_vec(),
        alphabet,
        start_index,
    }
}

fn compute_score(
    pattern_length: usize,
    errors: usize,
    current_location: i64,
    expected_location: i64,
) -> f64 {
    let accuracy = errors as f64 / pattern_length as f64;
    let proximity = (expected_location as f64 - current_location as f64).abs();
    accuracy + proximity / DISTANCE
}

fn find_pattern(haystack: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if from > haystack.len() || needle.len() > haystack.len().saturating_sub(from) {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|offset| from + offset)
}

fn search_chunk(
    text: &[u16],
    chunk: &BitapChunk,
    location: usize,
    last_bits: &mut Vec<u32>,
    bits: &mut Vec<u32>,
) -> (bool, f64) {
    let pattern = &chunk.pattern;
    let pattern_length = pattern.len();
    let text_length = text.len();
    let expected_location = location.min(text_length) as i64;
    let mut current_threshold = THRESHOLD;
    let mut search_from = expected_location as usize;

    while let Some(index) = find_pattern(text, pattern, search_from) {
        let score = compute_score(pattern_length, 0, index as i64, expected_location);
        current_threshold = current_threshold.min(score);
        search_from = index + pattern_length;
    }

    let mut best_location: i64 = -1;
    let mut final_score = 1.0_f64;
    let mut bin_max = (pattern_length + text_length) as i64;
    let mask = 1_u32 << (pattern_length - 1);
    last_bits.clear();

    for error_count in 0..pattern_length {
        let mut bin_min = 0_i64;
        let mut bin_mid = bin_max;
        while bin_min < bin_mid {
            let score = compute_score(
                pattern_length,
                error_count,
                expected_location + bin_mid,
                expected_location,
            );
            if score <= current_threshold {
                bin_min = bin_mid;
            } else {
                bin_max = bin_mid;
            }
            bin_mid = (bin_max - bin_min) / 2 + bin_min;
        }
        bin_max = bin_mid;

        let mut start = std::cmp::max(1, expected_location - bin_mid + 1);
        let finish =
            (expected_location + bin_mid).min(text_length as i64) as usize + pattern_length;

        bits.clear();
        bits.resize(finish + 2, 0);
        bits[finish + 1] = (1_u32.wrapping_shl(error_count as u32)).wrapping_sub(1);

        let mut j = finish as i64;
        while j >= start {
            let current_location = j - 1;
            let char_match = if current_location >= 0 && (current_location as usize) < text_length {
                chunk
                    .alphabet
                    .get(&text[current_location as usize])
                    .copied()
                    .unwrap_or(0)
            } else {
                0
            };

            let mut value = (bits[j as usize + 1].wrapping_shl(1) | 1) & char_match;
            if error_count > 0 {
                let next_last = last_bits.get(j as usize + 1).copied().unwrap_or(0);
                let current_last = last_bits.get(j as usize).copied().unwrap_or(0);
                value |= (next_last | current_last).wrapping_shl(1) | 1 | next_last;
            }
            bits[j as usize] = value;

            if bits[j as usize] & mask != 0 {
                final_score = compute_score(
                    pattern_length,
                    error_count,
                    current_location,
                    expected_location,
                );
                if final_score <= current_threshold {
                    current_threshold = final_score;
                    best_location = current_location;
                    if best_location <= expected_location {
                        break;
                    }
                    start = std::cmp::max(1, 2 * expected_location - best_location);
                }
            }
            j -= 1;
        }

        let score = compute_score(
            pattern_length,
            error_count + 1,
            expected_location,
            expected_location,
        );
        if score > current_threshold {
            break;
        }
        std::mem::swap(last_bits, bits);
    }

    (best_location >= 0, final_score.max(MIN_SCORE))
}

#[cfg(test)]
mod tests {
    use super::{normalize_for_search, search_documents, SearchDocument};

    #[test]
    fn when_normalizing_search_text_then_case_and_diacritics_are_ignored() {
        assert_eq!(normalize_for_search("Nǐ Hǎo"), "ni hao");
        assert_eq!(normalize_for_search("電腦"), "電腦");
        assert_eq!(normalize_for_search("Café"), "cafe");
    }

    #[test]
    fn when_query_exactly_matches_a_document_field_then_that_document_is_returned() {
        let docs = [
            SearchDocument::new(["你好", "你好", "nǐ hǎo", "hello/hi"]),
            SearchDocument::new(["電腦", "电脑", "diàn nǎo", "computer"]),
        ];

        let matches = search_documents("你好", &docs);

        assert_eq!(matches, vec![0]);
    }

    #[test]
    fn when_query_matches_a_definition_with_a_typo_then_best_score_is_ordered_first() {
        let docs = [
            SearchDocument::new(["你好", "你好", "nǐ hǎo", "hello"]),
            SearchDocument::new(["電腦", "电脑", "diàn nǎo", "computer"]),
        ];

        let matches = search_documents("hellp", &docs);

        assert_eq!(matches, vec![0]);
    }

    #[test]
    fn when_multiple_fields_match_then_score_matches_fuse_weighting() {
        let docs = [
            SearchDocument::new(["你好", "你好", "nǐ hǎo", "hello/hi"]),
            SearchDocument::new(["哈囉", "哈啰", "hā luō", "hello (loanword)"]),
        ];

        let matches = search_documents("hello", &docs);

        assert_eq!(matches, vec![0, 1]);
    }
}
