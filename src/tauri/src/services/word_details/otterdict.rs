//! OtterDict implementation of the word-details provider.

use std::time::Duration;

use reqwest::header::ACCEPT;
use reqwest::Client;
use serde::Deserialize;
use url::Url;

use super::{
    WordDetails, WordDetailsError, WordDetailsFuture, WordDetailsLookup, WordDetailsProvider,
    WordDetailsQuery, WordDetailsSource, WordExample, WordReading, WordSense,
};

const API_BASE_URL: &str = "https://mapi.otterdict.com";
const PUBLIC_BASE_URL: &str = "https://otterdict.com";
const LOCALE: &str = "en";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const PROVIDER_ID: &str = "otterdict";
const PROVIDER_LABEL: &str = "OtterDict";
const PROVIDER_ATTRIBUTION: &str =
    "CC-CEDICT / OtterDict. Examples from OtterDict (may be generated).";

/// Keyless OtterDict word-details provider.
pub struct OtterDictProvider {
    client: Client,
}

impl OtterDictProvider {
    /// Builds the provider with a bounded-timeout HTTP client.
    pub fn new() -> Result<Self, WordDetailsError> {
        let client = Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|_| WordDetailsError::ClientInitialization)?;
        Ok(Self { client })
    }
}

impl WordDetailsProvider for OtterDictProvider {
    fn lookup<'a>(&'a self, query: &'a WordDetailsQuery) -> WordDetailsFuture<'a> {
        Box::pin(async move {
            let url = api_url(&query.simplified);
            log::trace!("requesting OtterDict word details");
            let response = self
                .client
                .get(url)
                .header(ACCEPT, "application/json")
                .send()
                .await
                .map_err(classify_request_error)?;
            let status = response.status().as_u16();
            let body = response.text().await.map_err(classify_request_error)?;
            let lookup = interpret_response(status, &body, query)?;
            log::trace!(
                "OtterDict word details lookup completed: {}",
                if matches!(lookup, WordDetailsLookup::Found(_)) {
                    "found"
                } else {
                    "not found"
                }
            );
            Ok(lookup)
        })
    }
}

fn api_url(simplified: &str) -> Url {
    let mut url = Url::parse(API_BASE_URL).expect("OtterDict API base URL is valid");
    url.path_segments_mut()
        .expect("OtterDict API base URL supports path segments")
        .extend(["api", "word", simplified]);
    url.query_pairs_mut().append_pair("locale", LOCALE);
    url
}

fn source_link(simplified: &str) -> String {
    let mut url = Url::parse(PUBLIC_BASE_URL).expect("OtterDict public base URL is valid");
    url.path_segments_mut()
        .expect("OtterDict public base URL supports path segments")
        .extend([LOCALE, "word", simplified]);
    url.to_string()
}

// Request errors may include the encoded query URL, so keep only a safe kind.
fn classify_request_error(error: reqwest::Error) -> WordDetailsError {
    if error.is_timeout() {
        WordDetailsError::Timeout
    } else {
        WordDetailsError::Network
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OtterDictWord {
    #[serde(default)]
    simplified: Option<String>,
    #[serde(default)]
    traditional: Option<String>,
    #[serde(default)]
    reading_clusters: Option<Vec<OtterDictReadingCluster>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OtterDictReadingCluster {
    #[serde(default)]
    reading: Option<OtterDictReading>,
    #[serde(default)]
    definitions: Option<Vec<OtterDictDefinition>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OtterDictReading {
    #[serde(default)]
    pinyin_diacritic: Option<String>,
    #[serde(default)]
    pinyin_numbered: Option<String>,
    #[serde(default)]
    pinyin_plain: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OtterDictDefinition {
    #[serde(default)]
    meaning_en: Option<String>,
    #[serde(default)]
    examples: Option<Vec<OtterDictExample>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OtterDictExample {
    #[serde(default)]
    simplified: Option<String>,
    #[serde(default)]
    traditional: Option<String>,
    #[serde(default, rename = "vi")]
    translation: Option<String>,
}

fn interpret_response(
    status: u16,
    body: &str,
    query: &WordDetailsQuery,
) -> Result<WordDetailsLookup, WordDetailsError> {
    if status == 404 {
        return Ok(WordDetailsLookup::NotFound);
    }
    if !(200..300).contains(&status) {
        return Err(WordDetailsError::HttpStatus(status));
    }
    let raw: OtterDictWord = serde_json::from_str(body)
        .map_err(|error| WordDetailsError::InvalidResponse(format!("malformed JSON: {error}")))?;
    Ok(map_word(raw, query))
}

fn map_word(raw: OtterDictWord, query: &WordDetailsQuery) -> WordDetailsLookup {
    let simplified = clean_optional(raw.simplified).unwrap_or_else(|| query.simplified.clone());
    let traditional = clean_optional(raw.traditional);
    let readings = raw
        .reading_clusters
        .unwrap_or_default()
        .into_iter()
        .filter_map(map_reading_cluster)
        .collect::<Vec<_>>();
    if readings.is_empty() {
        return WordDetailsLookup::NotFound;
    }
    WordDetailsLookup::Found(WordDetails {
        simplified,
        traditional,
        readings,
        source: WordDetailsSource {
            id: PROVIDER_ID.to_string(),
            display_label: PROVIDER_LABEL.to_string(),
            attribution: PROVIDER_ATTRIBUTION.to_string(),
            source_link: source_link(&query.simplified),
        },
    })
}

fn map_reading_cluster(cluster: OtterDictReadingCluster) -> Option<WordReading> {
    let pinyin = cluster
        .reading
        .and_then(|reading| {
            [
                reading.pinyin_diacritic,
                reading.pinyin_numbered,
                reading.pinyin_plain,
            ]
            .into_iter()
            .find_map(clean_optional)
        })
        .unwrap_or_default();
    let senses = cluster
        .definitions
        .unwrap_or_default()
        .into_iter()
        .filter_map(map_definition)
        .collect::<Vec<_>>();
    if senses.is_empty() {
        return None;
    }
    Some(WordReading { pinyin, senses })
}

fn map_definition(definition: OtterDictDefinition) -> Option<WordSense> {
    let definition_text = clean_optional(definition.meaning_en)?;
    let examples = definition
        .examples
        .unwrap_or_default()
        .into_iter()
        .filter_map(map_example)
        .collect::<Vec<_>>();
    Some(WordSense {
        definition: definition_text,
        examples,
    })
}

fn map_example(example: OtterDictExample) -> Option<WordExample> {
    let text =
        clean_optional(example.simplified).or_else(|| clean_optional(example.traditional))?;
    let translation = clean_optional(example.translation)?;
    Some(WordExample { text, translation })
}

fn clean_optional(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(simplified: &str, traditional: &str) -> WordDetailsQuery {
        WordDetailsQuery {
            simplified: simplified.to_string(),
            traditional: traditional.to_string(),
        }
    }

    #[test]
    fn when_building_api_url_then_word_is_path_encoded_with_english_locale() {
        // Arrange
        let simplified = "委屈";

        // Act
        let url = api_url(simplified);

        // Assert
        assert_eq!(
            url.as_str(),
            "https://mapi.otterdict.com/api/word/%E5%A7%94%E5%B1%88?locale=en"
        );
    }

    #[test]
    fn when_parsing_recorded_weiqu_response_then_senses_and_examples_match_otterdict() {
        // Arrange
        let query = query("委屈", "委屈");
        let response = include_str!("../../../tests/fixtures/otterdict_weiqu.json");
        let expected_senses = vec![
            WordSense {
                definition: "to feel wronged".to_string(),
                examples: vec![WordExample {
                    text: "你觉得委屈吗？".to_string(),
                    translation: "Do you feel wronged?".to_string(),
                }],
            },
            WordSense {
                definition: "grievance".to_string(),
                examples: vec![WordExample {
                    text: "他心里感到很委屈。".to_string(),
                    translation: "He felt deeply wronged in his heart.".to_string(),
                }],
            },
            WordSense {
                definition: "to cause sb to feel wronged".to_string(),
                examples: vec![WordExample {
                    text: "你委屈我了。".to_string(),
                    translation: "You made me feel wronged.".to_string(),
                }],
            },
        ];

        // Act
        let lookup =
            interpret_response(200, response, &query).expect("recorded response should parse");

        // Assert
        let WordDetailsLookup::Found(details) = lookup else {
            panic!("recorded response should contain word details");
        };
        assert_eq!(details.readings.len(), 1);
        assert_eq!(details.readings[0].pinyin, "wěi qu");
        assert_eq!(details.readings[0].senses, expected_senses);
    }

    #[test]
    fn when_parsing_otterdict_response_then_source_metadata_credits_otterdict_and_cedict() {
        // Arrange
        let query = query("委屈", "委屈");
        let response = include_str!("../../../tests/fixtures/otterdict_weiqu.json");
        let expected_source = WordDetailsSource {
            id: "otterdict".to_string(),
            display_label: "OtterDict".to_string(),
            attribution: "CC-CEDICT / OtterDict. Examples from OtterDict (may be generated)."
                .to_string(),
            source_link: "https://otterdict.com/en/word/%E5%A7%94%E5%B1%88".to_string(),
        };

        // Act
        let WordDetailsLookup::Found(details) =
            interpret_response(200, response, &query).expect("recorded response should parse")
        else {
            panic!("recorded response should contain word details");
        };

        // Assert
        assert_eq!(details.simplified, "委屈");
        assert_eq!(details.traditional, None);
        assert_eq!(details.source, expected_source);
    }

    #[test]
    fn when_response_has_traditional_form_and_readings_then_both_are_preserved() {
        // Arrange
        let query = query("高兴", "高興");
        let response = r#"{
            "simplified": "高兴",
            "traditional": "高興",
            "readingClusters": [
                {
                    "reading": { "pinyinDiacritic": "gāo xìng" },
                    "definitions": [{ "meaningEn": "happy", "examples": [] }]
                },
                {
                    "reading": { "pinyinNumbered": "gao1 xing1" },
                    "definitions": [{ "meaningEn": "happy (variant)", "examples": [] }]
                }
            ]
        }"#;

        // Act
        let lookup = interpret_response(200, response, &query).expect("response should parse");

        // Assert
        let WordDetailsLookup::Found(details) = lookup else {
            panic!("response should contain word details");
        };
        assert_eq!(details.traditional.as_deref(), Some("高興"));
        assert_eq!(
            details
                .readings
                .iter()
                .map(|reading| reading.pinyin.as_str())
                .collect::<Vec<_>>(),
            vec!["gāo xìng", "gao1 xing1"]
        );
    }

    #[test]
    fn when_fields_are_blank_or_missing_then_blank_entries_are_skipped() {
        // Arrange
        let query = query("你好", "你好");
        let response = r#"{
            "simplified": "   ",
            "traditional": null,
            "readingClusters": [
                {
                    "reading": {
                        "pinyinDiacritic": "  ",
                        "pinyinNumbered": "ni3 hao3",
                        "pinyinPlain": null
                    },
                    "definitions": [
                        {
                            "meaningEn": "",
                            "examples": [{ "simplified": "你好", "vi": "Hello" }]
                        },
                        {
                            "meaningEn": "hello; hi",
                            "examples": [
                                { "simplified": "你好", "vi": "   " },
                                { "simplified": "你好！", "vi": "Hello!" }
                            ]
                        }
                    ]
                },
                {
                    "reading": { "pinyinDiacritic": "x" },
                    "definitions": []
                }
            ]
        }"#;

        // Act
        let lookup = interpret_response(200, response, &query).expect("response should parse");

        // Assert
        let WordDetailsLookup::Found(details) = lookup else {
            panic!("response should contain word details");
        };
        let expected_readings = vec![WordReading {
            pinyin: "ni3 hao3".to_string(),
            senses: vec![WordSense {
                definition: "hello; hi".to_string(),
                examples: vec![WordExample {
                    text: "你好！".to_string(),
                    translation: "Hello!".to_string(),
                }],
            }],
        }];
        assert_eq!(details.simplified, "你好");
        assert_eq!(details.traditional, None);
        assert_eq!(details.readings, expected_readings);
    }

    #[test]
    fn when_response_has_no_usable_readings_then_lookup_is_not_found() {
        // Arrange
        let query = query("无", "無");
        let response = r#"{"simplified":"无","traditional":"無","readingClusters":[]}"#;

        // Act
        let lookup = interpret_response(200, response, &query).expect("response should parse");

        // Assert
        assert_eq!(lookup, WordDetailsLookup::NotFound);
    }

    #[test]
    fn when_status_is_not_found_then_lookup_is_not_found() {
        // Arrange
        let query = query("无", "無");

        // Act
        let lookup = interpret_response(404, r#"{"error":"Not Found"}"#, &query)
            .expect("404 should be reported as not found");

        // Assert
        assert_eq!(lookup, WordDetailsLookup::NotFound);
    }

    #[test]
    fn when_status_is_non_success_then_http_status_error_is_returned() {
        // Arrange
        let query = query("你好", "你好");

        // Act
        let result = interpret_response(503, "service unavailable", &query);

        // Assert
        assert_eq!(result, Err(WordDetailsError::HttpStatus(503)));
    }

    #[test]
    fn when_body_is_invalid_json_then_invalid_response_error_is_returned() {
        // Arrange
        let query = query("你好", "你好");

        // Act
        let result = interpret_response(200, r#"{"simplified":"你好""#, &query);

        // Assert
        assert!(matches!(result, Err(WordDetailsError::InvalidResponse(_))));
    }
}
