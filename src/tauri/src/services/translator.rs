//! Coordinates native OCR and dictionary lookup into a translated OCR
//! response. Keeps OCR and dictionary services independent: this service
//! concatenates recognized item text, segments it with the dictionary
//! tokenizer, and resolves translations across default and local dictionaries.

use serde::{Deserialize, Serialize};
use tauri::ipc::{InvokeBody, Request};
use tauri::State;

use crate::services::dictionary::{DictionaryEntry, DictionaryService};
use crate::services::ocr::{OcrResult, OcrService};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrResponse {
    pub ocr_result: OcrResult,
    pub translations: Vec<DictionaryEntry>,
}

/// Composes OCR recognition with dictionary segmentation and lookup.
#[derive(Clone)]
pub struct TranslatorService {
    ocr: OcrService,
    dictionary: DictionaryService,
}

impl TranslatorService {
    pub fn new(ocr: OcrService, dictionary: DictionaryService) -> Self {
        Self { ocr, dictionary }
    }

    pub async fn recognize_and_translate(&self, png: Vec<u8>) -> Result<OcrResponse, String> {
        let mut ocr_result = self.ocr.recognize_png(png).await?;
        let combined_text: String = ocr_result
            .results
            .iter()
            .map(|item| item.text.as_str())
            .collect();
        let segmented_text = self.dictionary.segment_text(&combined_text).await?;
        ocr_result.segmented_text = segmented_text;
        let translations = self
            .dictionary
            .entries_for_words(&ocr_result.segmented_text)
            .await?;
        log::trace!(
            "translated OCR result: {} segments, {} dictionary entries",
            ocr_result.segmented_text.len(),
            translations.len()
        );
        Ok(OcrResponse {
            ocr_result,
            translations,
        })
    }
}

#[tauri::command]
pub async fn perform_ocr_with_screenshot(
    request: Request<'_>,
    translator: State<'_, TranslatorService>,
) -> Result<OcrResponse, String> {
    let png = match request.body() {
        InvokeBody::Raw(bytes) => bytes.clone(),
        _ => return Err("perform_ocr_with_screenshot expects a raw PNG body".to_string()),
    };
    if png.is_empty() {
        return Err("perform_ocr_with_screenshot received an empty screenshot".to_string());
    }

    log::trace!("perform_ocr_with_screenshot received {} bytes", png.len());
    translator
        .recognize_and_translate(png)
        .await
        .map_err(|error| {
            log::error!("OCR request failed: {error}");
            error
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};
    use tokio::sync::mpsc as tokio_mpsc;
    use uuid::Uuid;

    use crate::services::dictionary::{
        CreateDictionaryEntryPayload, CreateDictionaryPayload, DictionaryDefinition, DictionaryType,
    };
    use crate::services::ocr::{
        EngineFactory, OcrEngine, OcrResultItem, OcrService, StatusListener,
    };

    struct FnEngine<F> {
        recognize: F,
    }

    impl<F> OcrEngine for FnEngine<F>
    where
        F: Fn(&[u8]) -> Result<OcrResult, String> + Send + Sync,
    {
        fn recognize_png(&self, png: &[u8]) -> Result<OcrResult, String> {
            (self.recognize)(png)
        }
    }

    fn ok_text(text: &str) -> OcrResult {
        OcrResult {
            results: vec![OcrResultItem {
                coordinates: vec![vec![0, 0], vec![10, 0], vec![10, 10], vec![0, 10]],
                text: text.to_string(),
                confidence: 0.98,
            }],
            segmented_text: Vec::new(),
        }
    }

    fn recording_listener() -> StatusListener {
        let (sender, _receiver) = tokio_mpsc::unbounded_channel();
        Arc::new(move |status| {
            let _ = sender.send(status);
        })
    }

    struct TempDirectory {
        path: PathBuf,
    }

    impl TempDirectory {
        fn new() -> Self {
            Self {
                path: std::env::temp_dir()
                    .join(format!("fanyi-translator-test-{}", Uuid::new_v4())),
            }
        }

        fn dictionaries_dir(&self) -> PathBuf {
            self.path.join("dictionaries")
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn test_dictionary_service(temp: &TempDirectory) -> DictionaryService {
        DictionaryService::new(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/dictionary_sample.u8"),
            temp.dictionaries_dir(),
        )
    }

    fn text_items_factory(items: &'static [&'static str]) -> EngineFactory {
        Arc::new(move || {
            let items: Vec<String> = items.iter().map(|text| (*text).to_string()).collect();
            Ok(Arc::new(FnEngine {
                recognize: move |_png: &[u8]| {
                    Ok(OcrResult {
                        results: items
                            .iter()
                            .map(|text| OcrResultItem {
                                coordinates: vec![
                                    vec![0, 0],
                                    vec![10, 0],
                                    vec![10, 10],
                                    vec![0, 10],
                                ],
                                text: text.clone(),
                                confidence: 0.98,
                            })
                            .collect(),
                        segmented_text: Vec::new(),
                    })
                },
            }) as Arc<dyn OcrEngine>)
        })
    }

    fn mutable_text_factory(text: Arc<Mutex<String>>) -> EngineFactory {
        Arc::new(move || {
            let text = Arc::clone(&text);
            Ok(Arc::new(FnEngine {
                recognize: move |_png: &[u8]| {
                    let text = text.lock().expect("text lock").clone();
                    Ok(ok_text(&text))
                },
            }) as Arc<dyn OcrEngine>)
        })
    }

    async fn create_local_entry(
        dictionary: &DictionaryService,
        simplified: &str,
        traditional: &str,
    ) -> String {
        let local = dictionary
            .create_dictionary(CreateDictionaryPayload {
                name: "Local Words".to_string(),
                url: None,
            })
            .await
            .expect("local dictionary should be created");
        dictionary
            .create_dictionary_entry(
                &local.id,
                CreateDictionaryEntryPayload {
                    simplified: simplified.to_string(),
                    traditional: traditional.to_string(),
                    pinyin: "tian1 qi4 hen3 hao3".to_string(),
                    definitions: vec!["local definition".to_string()],
                },
            )
            .await
            .expect("local entry should be created");
        local.id
    }

    #[tokio::test]
    async fn when_ocr_returns_chinese_items_then_segmented_text_and_translations_use_dictionary() {
        // Arrange
        let ocr = OcrService::new(text_items_factory(&["你好", "世界"]), recording_listener());
        let temp = TempDirectory::new();
        let dictionary = test_dictionary_service(&temp);
        let translator = TranslatorService::new(ocr, dictionary);

        // Act
        let response = translator
            .recognize_and_translate(vec![1])
            .await
            .expect("OCR should succeed");

        // Assert
        assert_eq!(response.ocr_result.segmented_text, vec!["你好", "世界"]);
        assert_eq!(
            response
                .translations
                .iter()
                .map(|entry| entry.simplified.as_str())
                .collect::<Vec<_>>(),
            vec!["你好", "世界"]
        );
        assert_eq!(response.translations[0].definitions[0].definition, "hello");
    }

    #[tokio::test]
    async fn when_local_entry_is_created_then_ocr_segmentation_and_translations_use_it() {
        // Arrange
        let text = Arc::new(Mutex::new("你好世界".to_string()));
        let ocr = OcrService::new(mutable_text_factory(text), recording_listener());
        let temp = TempDirectory::new();
        let dictionary = test_dictionary_service(&temp);
        let translator = TranslatorService::new(ocr, dictionary.clone());
        let baseline = translator
            .recognize_and_translate(vec![1])
            .await
            .expect("baseline OCR should succeed");
        create_local_entry(&dictionary, "你好世界", "你好世界").await;

        // Act
        let with_local = translator
            .recognize_and_translate(vec![1])
            .await
            .expect("local OCR should succeed");

        // Assert
        assert_eq!(baseline.ocr_result.segmented_text, vec!["你好", "世界"]);
        assert_eq!(with_local.ocr_result.segmented_text, vec!["你好世界"]);
        assert_eq!(with_local.translations[0].simplified, "你好世界");
    }

    #[tokio::test]
    async fn when_local_entry_is_updated_and_deleted_then_ocr_segmentation_follows_changes() {
        // Arrange
        let text = Arc::new(Mutex::new("你好世界".to_string()));
        let ocr = OcrService::new(
            mutable_text_factory(Arc::clone(&text)),
            recording_listener(),
        );
        let temp = TempDirectory::new();
        let dictionary = test_dictionary_service(&temp);
        let translator = TranslatorService::new(ocr, dictionary.clone());
        let dictionary_id = create_local_entry(&dictionary, "你好世界", "你好世界").await;
        let entry = dictionary
            .entry_of_word("你好世界")
            .await
            .expect("lookup should succeed")
            .expect("entry should exist");
        let created = translator
            .recognize_and_translate(vec![1])
            .await
            .expect("created OCR should succeed");

        // Act
        dictionary
            .update_dictionary_entry(
                &dictionary_id,
                &entry.id,
                CreateDictionaryEntryPayload {
                    simplified: "世界你好".to_string(),
                    traditional: "世界你好".to_string(),
                    pinyin: "shi4 jie4 ni3 hao3".to_string(),
                    definitions: vec!["updated local definition".to_string()],
                },
            )
            .await
            .expect("update should succeed");
        *text.lock().expect("text lock") = "世界你好".to_string();
        let updated = translator
            .recognize_and_translate(vec![1])
            .await
            .expect("updated OCR should succeed");
        dictionary
            .delete_dictionary_entry(&dictionary_id, &entry.id)
            .await
            .expect("delete should succeed");
        let deleted = translator
            .recognize_and_translate(vec![1])
            .await
            .expect("deleted OCR should succeed");

        // Assert
        assert_eq!(created.ocr_result.segmented_text, vec!["你好世界"]);
        assert_eq!(updated.ocr_result.segmented_text, vec!["世界你好"]);
        assert_eq!(deleted.ocr_result.segmented_text, vec!["世界", "你好"]);
    }

    #[tokio::test]
    async fn when_ocr_recognition_fails_then_translation_processing_returns_the_same_error() {
        // Arrange
        let factory: EngineFactory = Arc::new(|| {
            Ok(Arc::new(FnEngine {
                recognize: |_png: &[u8]| Err("recognition failed".to_string()),
            }) as Arc<dyn OcrEngine>)
        });
        let ocr = OcrService::new(factory, recording_listener());
        let temp = TempDirectory::new();
        let dictionary = test_dictionary_service(&temp);
        let translator = TranslatorService::new(ocr, dictionary);

        // Act
        let result = translator.recognize_and_translate(vec![1]).await;

        // Assert
        assert_eq!(result, Err("recognition failed".to_string()));
    }

    #[tokio::test]
    async fn when_ocr_service_is_shutdown_then_requests_still_fail_with_shutdown_error() {
        // Arrange
        let ocr = OcrService::new(text_items_factory(&["你好"]), recording_listener());
        let temp = TempDirectory::new();
        let dictionary = test_dictionary_service(&temp);
        let translator = TranslatorService::new(ocr.clone(), dictionary);
        ocr.shutdown().await;

        // Act
        let result = translator.recognize_and_translate(vec![1]).await;

        // Assert
        assert_eq!(result, Err("OCR service is shut down".to_string()));
    }

    #[test]
    fn when_serializing_an_ocr_response_then_json_matches_the_renderer_contract() {
        // Arrange
        let result = OcrResult {
            results: vec![OcrResultItem {
                coordinates: vec![vec![0, 0], vec![100, 0], vec![100, 20], vec![0, 20]],
                text: "你好世界".to_string(),
                confidence: 0.5,
            }],
            segmented_text: Vec::new(),
        };
        let response = OcrResponse {
            ocr_result: result,
            translations: Vec::new(),
        };

        // Act
        let json = serde_json::to_value(&response).expect("response should serialize");

        // Assert
        assert_eq!(
            json,
            serde_json::json!({
                "ocrResult": {
                    "results": [{
                        "coordinates": [[0, 0], [100, 0], [100, 20], [0, 20]],
                        "text": "你好世界",
                        "confidence": 0.5
                    }],
                    "segmented_text": []
                },
                "translations": []
            })
        );
    }

    #[test]
    fn when_serializing_an_ocr_response_with_translations_then_dictionary_entries_are_kept() {
        // Arrange
        let response = OcrResponse {
            ocr_result: OcrResult {
                results: Vec::new(),
                segmented_text: vec!["你好".to_string()],
            },
            translations: vec![DictionaryEntry {
                id: "entry-1".to_string(),
                traditional: "你好".to_string(),
                simplified: "你好".to_string(),
                pinyin: "nǐ hǎo".to_string(),
                definitions: vec![DictionaryDefinition {
                    definition: "hello".to_string(),
                    source_dictionary_name: "Local Words".to_string(),
                    dictionary_type: DictionaryType::Custom,
                    links: Vec::new(),
                }],
            }],
        };

        // Act
        let json = serde_json::to_value(&response).expect("response should serialize");

        // Assert
        assert_eq!(
            json["translations"][0]["definitions"][0]["sourceDictionaryName"],
            "Local Words"
        );
    }
}
