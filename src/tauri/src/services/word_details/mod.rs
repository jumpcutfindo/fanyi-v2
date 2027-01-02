//! Provider-neutral word-details lookup exposed to the renderer.

mod otterdict;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::State;

const MAX_QUERY_FIELD_LENGTH: usize = 128;

/// Input for a word-details lookup from the selected dictionary entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordDetailsQuery {
    pub simplified: String,
    pub traditional: String,
}

/// A reading with its senses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordReading {
    pub pinyin: String,
    pub senses: Vec<WordSense>,
}

/// A definition and its example sentences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordSense {
    pub definition: String,
    pub examples: Vec<WordExample>,
}

/// An example sentence paired with its translation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordExample {
    pub text: String,
    pub translation: String,
}

/// Attribution metadata for the provider that supplied the details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordDetailsSource {
    pub id: String,
    pub display_label: String,
    pub attribution: String,
    pub source_link: String,
}

/// Provider-neutral word details rendered by the details panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordDetails {
    pub simplified: String,
    pub traditional: Option<String>,
    pub readings: Vec<WordReading>,
    pub source: WordDetailsSource,
}

/// Outcome of a provider lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordDetailsLookup {
    Found(WordDetails),
    NotFound,
}

/// Typed failures from a word-details provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordDetailsError {
    InvalidQuery(String),
    ClientInitialization,
    Timeout,
    Network,
    HttpStatus(u16),
    InvalidResponse(String),
}

impl std::fmt::Display for WordDetailsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidQuery(reason) => write!(formatter, "invalid word details query: {reason}"),
            Self::ClientInitialization => {
                write!(formatter, "failed to initialize word details HTTP client")
            }
            Self::Timeout => write!(formatter, "word details request timed out"),
            Self::Network => write!(formatter, "word details request failed"),
            Self::HttpStatus(status) => {
                write!(formatter, "word details provider returned HTTP {status}")
            }
            Self::InvalidResponse(detail) => {
                write!(formatter, "invalid word details response: {detail}")
            }
        }
    }
}

impl std::error::Error for WordDetailsError {}

/// Future returned by [`WordDetailsProvider::lookup`].
pub type WordDetailsFuture<'a> =
    Pin<Box<dyn Future<Output = Result<WordDetailsLookup, WordDetailsError>> + Send + 'a>>;

/// Provider boundary for normalized word details.
pub trait WordDetailsProvider: Send + Sync {
    /// Looks up details for a validated query without logging word content.
    fn lookup<'a>(&'a self, query: &'a WordDetailsQuery) -> WordDetailsFuture<'a>;
}

/// Provider-agnostic lookup service behind the `get_word_details` command.
#[derive(Clone)]
pub struct WordDetailsService {
    provider: Arc<dyn WordDetailsProvider>,
}

impl WordDetailsService {
    /// Wraps the configured provider.
    pub fn new(provider: Arc<dyn WordDetailsProvider>) -> Self {
        Self { provider }
    }

    /// Validates the query and returns normalized details from the provider.
    pub async fn lookup(
        &self,
        query: &WordDetailsQuery,
    ) -> Result<WordDetailsLookup, WordDetailsError> {
        validate_query(query)?;
        log::trace!("word details lookup started");
        let result = self.provider.lookup(query).await;
        match &result {
            Ok(WordDetailsLookup::Found(_)) => {
                log::trace!("word details lookup found details");
            }
            Ok(WordDetailsLookup::NotFound) => {
                log::trace!("word details lookup found no details");
            }
            Err(error) => log::warn!("word details lookup failed: {error}"),
        }
        result
    }
}

/// Builds the configured word-details service for Tauri startup.
pub fn create_service() -> Result<WordDetailsService, String> {
    let provider = otterdict::OtterDictProvider::new()
        .map_err(|error| format!("failed to initialize word details provider: {error}"))?;
    Ok(WordDetailsService::new(Arc::new(provider)))
}

fn validate_query(query: &WordDetailsQuery) -> Result<(), WordDetailsError> {
    validate_field("simplified", &query.simplified)?;
    validate_field("traditional", &query.traditional)?;
    Ok(())
}

fn validate_field(field: &str, value: &str) -> Result<(), WordDetailsError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(WordDetailsError::InvalidQuery(format!(
            "{field} word must not be empty"
        )));
    }
    if trimmed.chars().count() > MAX_QUERY_FIELD_LENGTH {
        return Err(WordDetailsError::InvalidQuery(format!(
            "{field} word is too long"
        )));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(WordDetailsError::InvalidQuery(format!(
            "{field} word contains control characters"
        )));
    }
    Ok(())
}

fn to_command_result(
    result: Result<WordDetailsLookup, WordDetailsError>,
) -> Result<Option<WordDetails>, String> {
    match result {
        Ok(WordDetailsLookup::Found(details)) => Ok(Some(details)),
        Ok(WordDetailsLookup::NotFound) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

#[tauri::command]
pub async fn get_word_details(
    query: WordDetailsQuery,
    service: State<'_, WordDetailsService>,
) -> Result<Option<WordDetails>, String> {
    to_command_result(service.lookup(&query).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeProvider {
        result: Result<WordDetailsLookup, WordDetailsError>,
    }

    impl WordDetailsProvider for FakeProvider {
        fn lookup<'a>(&'a self, _query: &'a WordDetailsQuery) -> WordDetailsFuture<'a> {
            let result = self.result.clone();
            Box::pin(async move { result })
        }
    }

    fn test_query() -> WordDetailsQuery {
        WordDetailsQuery {
            simplified: "委屈".to_string(),
            traditional: "委屈".to_string(),
        }
    }

    fn test_details() -> WordDetails {
        WordDetails {
            simplified: "委屈".to_string(),
            traditional: None,
            readings: vec![WordReading {
                pinyin: "wěi qu".to_string(),
                senses: vec![WordSense {
                    definition: "to feel wronged".to_string(),
                    examples: vec![WordExample {
                        text: "你觉得委屈吗？".to_string(),
                        translation: "Do you feel wronged?".to_string(),
                    }],
                }],
            }],
            source: WordDetailsSource {
                id: "fake-provider".to_string(),
                display_label: "Fake Provider".to_string(),
                attribution: "Fake attribution".to_string(),
                source_link: "https://example.com/word".to_string(),
            },
        }
    }

    fn service_with(result: Result<WordDetailsLookup, WordDetailsError>) -> WordDetailsService {
        WordDetailsService::new(Arc::new(FakeProvider { result }))
    }

    #[tokio::test]
    async fn when_service_uses_fake_provider_then_found_details_keep_provider_source() {
        // Arrange
        let details = test_details();
        let service = service_with(Ok(WordDetailsLookup::Found(details.clone())));

        // Act
        let result = service.lookup(&test_query()).await;

        // Assert
        assert_eq!(result, Ok(WordDetailsLookup::Found(details)));
    }

    #[tokio::test]
    async fn when_provider_reports_not_found_then_service_returns_not_found() {
        // Arrange
        let service = service_with(Ok(WordDetailsLookup::NotFound));

        // Act
        let result = service.lookup(&test_query()).await;

        // Assert
        assert_eq!(result, Ok(WordDetailsLookup::NotFound));
    }

    #[tokio::test]
    async fn when_provider_fails_then_service_preserves_the_typed_error() {
        // Arrange
        let service = service_with(Err(WordDetailsError::Timeout));

        // Act
        let result = service.lookup(&test_query()).await;

        // Assert
        assert_eq!(result, Err(WordDetailsError::Timeout));
    }

    #[tokio::test]
    async fn when_query_word_is_blank_then_service_rejects_it_before_lookup() {
        // Arrange
        let service = service_with(Ok(WordDetailsLookup::Found(test_details())));
        let query = WordDetailsQuery {
            simplified: "   ".to_string(),
            traditional: "委屈".to_string(),
        };

        // Act
        let result = service.lookup(&query).await;

        // Assert
        assert_eq!(
            result,
            Err(WordDetailsError::InvalidQuery(
                "simplified word must not be empty".to_string()
            ))
        );
    }

    #[tokio::test]
    async fn when_query_word_contains_control_characters_then_service_rejects_it() {
        // Arrange
        let service = service_with(Ok(WordDetailsLookup::Found(test_details())));
        let query = WordDetailsQuery {
            simplified: "委\n屈".to_string(),
            traditional: "委屈".to_string(),
        };

        // Act
        let result = service.lookup(&query).await;

        // Assert
        assert_eq!(
            result,
            Err(WordDetailsError::InvalidQuery(
                "simplified word contains control characters".to_string()
            ))
        );
    }

    #[test]
    fn when_command_result_is_built_then_found_not_found_and_errors_map_to_the_wire_shape() {
        // Arrange
        let details = test_details();

        // Act
        let found = to_command_result(Ok(WordDetailsLookup::Found(details.clone())));
        let missing = to_command_result(Ok(WordDetailsLookup::NotFound));
        let failed = to_command_result(Err(WordDetailsError::Timeout));

        // Assert
        assert_eq!(found, Ok(Some(details)));
        assert_eq!(missing, Ok(None));
        assert_eq!(failed, Err("word details request timed out".to_string()));
    }
}
