//! Dictionary fuzzy search backed by `frizbee`: each entry is normalized into
//! one searchable haystack (traditional, simplified, pinyin, definitions) and
//! matched with Smith-Waterman alignment. Matching is parallel and
//! case/diacritic-insensitive, allowing up to one typo per four query
//! characters (capped at two). Results must reach the query's per-character
//! match score minus one mismatch penalty per allowed typo, and sort by
//! descending score.

use frizbee::{CaseMatching, Config, Matcher, Scoring, UnicodeMatching};
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

const MAX_TYPOS: u16 = 2;
const CHARS_PER_TYPO: usize = 4;

/// One dictionary row's normalized searchable fields joined into a single
/// haystack in order: traditional, simplified, pinyin, definitions.
#[derive(Debug, Clone)]
pub(super) struct SearchDocument {
    haystack: String,
}

impl SearchDocument {
    pub(super) fn new(fields: [&str; 4]) -> Self {
        let haystack = fields
            .iter()
            .map(|value| normalize_for_search(value))
            .filter(|value| !value.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        Self { haystack }
    }
}

impl AsRef<str> for SearchDocument {
    fn as_ref(&self) -> &str {
        &self.haystack
    }
}

/// Lowercases and strips diacritics for search input.
pub(super) fn normalize_for_search(value: &str) -> String {
    value
        .to_lowercase()
        .nfd()
        .filter(|character| !is_combining_mark(*character))
        .collect()
}

/// Returns matching document indices ordered by descending match score, with
/// ties kept in original document order.
pub(super) fn search_documents<S: AsRef<str> + Sync>(query: &str, documents: &[S]) -> Vec<usize> {
    let normalized = normalize_for_search(query);
    let query = normalized.trim();
    if query.is_empty() || documents.is_empty() {
        return Vec::new();
    }

    let char_count = query.chars().count();
    let max_typos = (char_count / CHARS_PER_TYPO).min(usize::from(MAX_TYPOS)) as u16;
    let config = Config {
        max_typos: Some(max_typos),
        casing: CaseMatching::Ignore,
        unicode: UnicodeMatching::Always,
        ..Config::default()
    };
    let mut matcher = Matcher::new(query, &config);
    let scoring = Scoring::default();
    let per_character_score = scoring
        .match_score
        .saturating_add(scoring.matching_case_bonus);
    let min_score = (char_count.min(usize::from(u16::MAX)) as u16)
        .saturating_mul(per_character_score)
        .saturating_sub(max_typos.saturating_mul(scoring.mismatch_penalty));

    matcher
        .match_list_parallel(documents, 0)
        .into_iter()
        .filter(|matched| matched.score >= min_score)
        .map(|matched| matched.index as usize)
        .collect()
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

        let matches = search_documents("helo", &docs);

        assert_eq!(matches, vec![0]);
    }

    #[test]
    fn when_multiple_fields_match_then_higher_scores_are_ordered_first() {
        let docs = [
            SearchDocument::new(["你好", "你好", "nǐ hǎo", "hello/hi"]),
            SearchDocument::new(["哈囉", "哈啰", "hā luō", "hello (loanword)"]),
        ];

        let matches = search_documents("hello", &docs);

        assert_eq!(matches, vec![0, 1]);
    }

    #[test]
    fn when_query_has_no_matching_characters_then_no_documents_are_returned() {
        let docs = [
            SearchDocument::new(["你好", "你好", "nǐ hǎo", "hello"]),
            SearchDocument::new(["電腦", "电脑", "diàn nǎo", "computer"]),
        ];

        let matches = search_documents("zzzzzz", &docs);

        assert!(matches.is_empty());
    }
}
