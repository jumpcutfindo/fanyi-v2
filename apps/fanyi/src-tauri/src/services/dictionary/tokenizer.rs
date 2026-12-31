//! Dictionary-aware Chinese segmentation using `jieba-rs`. The tokenizer starts
//! from the embedded jieba dictionary and adds every dictionary headword
//! (traditional and simplified), so OCR text splits along known entries.

use std::collections::HashSet;
use std::sync::Mutex;

use jieba_rs::Jieba;

/// Multiplier applied to jieba's suggested word frequency so dictionary
/// headwords win against conflicting multi-character entries in jieba's
/// embedded corpus (for example `今天` + `天气` over `今天天气`).
const DICTIONARY_FREQ_BOOST: usize = 100;

/// Lazily built tokenizer shared by the dictionary service. Words added after
/// initialization are inserted incrementally; removing a word rebuilds the
/// tokenizer on the next segmentation because jieba-rs has no removal API.
pub(super) struct Tokenizer {
    jieba: Mutex<Option<Jieba>>,
}

impl Tokenizer {
    pub(super) fn new() -> Self {
        Self {
            jieba: Mutex::new(None),
        }
    }

    /// Segments `text`, building the tokenizer from the words returned by
    /// `words` on first use. The closure is only called while building.
    pub(super) fn segment(&self, words: impl FnOnce() -> Vec<String>, text: &str) -> Vec<String> {
        let mut guard = self.jieba.lock().expect("tokenizer lock poisoned");
        if guard.is_none() {
            *guard = Some(build_jieba(&words()));
        }
        let jieba = guard.as_ref().expect("tokenizer was initialized above");
        jieba
            .cut(text, true)
            .into_iter()
            .map(|token| token.word.to_string())
            .collect()
    }

    /// Applies dictionary word changes to an initialized tokenizer. Returns
    /// early when the tokenizer has not been built yet; the next segment call
    /// builds it from the current words.
    pub(super) fn sync_words(&self, old_words: &[String], new_words: &[String]) {
        let mut guard = self.jieba.lock().expect("tokenizer lock poisoned");
        let Some(jieba) = guard.as_mut() else {
            return;
        };

        let old_set: HashSet<&str> = old_words.iter().map(String::as_str).collect();
        let new_set: HashSet<&str> = new_words.iter().map(String::as_str).collect();
        if old_set.iter().any(|word| !new_set.contains(word)) {
            *guard = None;
            return;
        }

        for word in new_words {
            if !old_set.contains(word.as_str()) {
                add_dictionary_word(jieba, word);
            }
        }
    }
}

fn add_dictionary_word(jieba: &mut Jieba, word: &str) {
    let freq = jieba
        .suggest_freq(word)
        .saturating_mul(DICTIONARY_FREQ_BOOST)
        .max(1);
    jieba.add_word(word, Some(freq), None);
}

fn build_jieba(words: &[String]) -> Jieba {
    let mut jieba = Jieba::new();
    for word in words {
        add_dictionary_word(&mut jieba, word);
    }
    jieba
}

#[cfg(test)]
mod tests {
    use super::Tokenizer;

    #[test]
    fn when_segmenting_with_dictionary_words_then_words_are_kept_together() {
        // Arrange
        let tokenizer = Tokenizer::new();
        let words = vec!["你好世界".to_string()];

        // Act
        let tokens = tokenizer.segment(|| words.clone(), "你好世界");

        // Assert
        assert_eq!(tokens, vec!["你好世界"]);
    }

    #[test]
    fn when_a_word_is_removed_then_the_next_segmentation_rebuilds_without_it() {
        // Arrange
        let tokenizer = Tokenizer::new();
        let with_word = vec!["你好世界".to_string()];
        let without_word: Vec<String> = Vec::new();
        let before = tokenizer.segment(|| with_word.clone(), "你好世界");

        // Act
        tokenizer.sync_words(&with_word, &without_word);
        let after = tokenizer.segment(|| without_word.clone(), "你好世界");

        // Assert
        assert_eq!(before, vec!["你好世界"]);
        assert_eq!(after, vec!["你好", "世界"]);
    }

    #[test]
    fn when_a_word_is_added_then_the_initialized_tokenizer_joins_it_without_rebuild() {
        // Arrange
        let tokenizer = Tokenizer::new();
        let without_word: Vec<String> = Vec::new();
        let with_word = vec!["你好世界".to_string()];
        tokenizer.segment(|| without_word.clone(), "你好");

        // Act
        tokenizer.sync_words(&without_word, &with_word);
        let tokens = tokenizer.segment(|| with_word.clone(), "你好世界");

        // Assert
        assert_eq!(tokens, vec!["你好世界"]);
    }
}
