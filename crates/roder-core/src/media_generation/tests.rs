use super::*;
use roder_api::policy_mode::PolicyMode;

fn temp_config() -> (RuntimeMediaGenerationConfig, PathBuf) {
    let dir = std::env::temp_dir().join(format!("roder-media-gen-{}", uuid::Uuid::new_v4()));
    let config = RuntimeMediaGenerationConfig {
        artifacts_dir: Some(dir.clone()),
        ..RuntimeMediaGenerationConfig::default()
    };
    (config, dir)
}

fn request(prompt: &str) -> MediaGenerationRequest {
    MediaGenerationRequest {
        prompt: prompt.to_string(),
        ..MediaGenerationRequest::default()
    }
}

#[tokio::test]
async fn unconfigured_generation_never_creates_a_placeholder() {
    let (config, dir) = temp_config();
    let service = MediaGenerationService::new(Vec::new(), config);
    assert_eq!(service.default_selection(), ImageDefault::default());
    let error = service
        .generate_image(request("cover art"))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("roder media providers"));
    assert!(!dir.exists());
}

#[tokio::test]
async fn fake_image_generation_persists_artifacts_in_store() {
    let (mut config, dir) = temp_config();
    config.default_provider = Some(FAKE_MEDIA_PROVIDER_ID.to_owned());
    let service = MediaGenerationService::new(Vec::new(), config);

    let response = service
        .generate_image(MediaGenerationRequest {
            count: Some(2),
            ..request("two tiny images")
        })
        .await
        .unwrap();

    assert_eq!(response.provider, FAKE_MEDIA_PROVIDER_ID);
    assert_eq!(response.outputs.len(), 2);
    for output in &response.outputs {
        assert!(
            output
                .artifact
                .store_path
                .starts_with(&*dir.display().to_string())
        );
        assert!(output.artifact.roder_owned);
        assert_eq!(
            output
                .artifact
                .generation
                .as_ref()
                .map(|generation| generation.provider.as_str()),
            Some(FAKE_MEDIA_PROVIDER_ID)
        );
    }
    assert_eq!(service.store().unwrap().list().unwrap().len(), 2);
}

#[tokio::test]
async fn generation_limits_and_missing_provider_fail_with_clear_errors() {
    let (config, _dir) = temp_config();
    let service = MediaGenerationService::new(Vec::new(), config);

    let empty_prompt = service.generate_image(request(" ")).await.unwrap_err();
    assert!(empty_prompt.to_string().contains("non-empty prompt"));

    let too_many = service
        .generate_image(MediaGenerationRequest {
            count: Some(5),
            ..request("too many")
        })
        .await
        .unwrap_err();
    assert!(too_many.to_string().contains("configured limit is 1..=4"));

    let missing_provider = service
        .generate_image(MediaGenerationRequest {
            provider: Some("missing".to_string()),
            ..request("nope")
        })
        .await
        .unwrap_err();
    assert!(
        missing_provider
            .to_string()
            .contains("image provider \"missing\" is not available")
    );

    let edit_without_inputs = service
        .generate_image(MediaGenerationRequest {
            action: Some(ImageGenerationAction::Edit),
            ..request("edit nothing")
        })
        .await
        .unwrap_err();
    assert!(
        edit_without_inputs
            .to_string()
            .contains("edit action requires at least one input")
    );
}

#[tokio::test]
async fn input_artifacts_are_resolved_into_inline_images_for_the_provider() {
    struct CapturingProvider {
        captured: std::sync::Mutex<Option<MediaGenerationRequest>>,
    }

    #[async_trait::async_trait]
    impl MediaGeneratorProvider for CapturingProvider {
        fn provider_id(&self) -> &str {
            "capture"
        }

        fn descriptor(&self) -> MediaProviderDescriptor {
            MediaProviderDescriptor {
                id: "capture".to_string(),
                display_name: "Capture".to_string(),
                supports_images: true,
                configured: true,
                ..MediaProviderDescriptor::default()
            }
        }

        async fn generate_image(
            &self,
            request: MediaGenerationRequest,
        ) -> anyhow::Result<ImageGenerationBatch> {
            *self.captured.lock().unwrap() = Some(request);
            Ok(ImageGenerationBatch {
                provider: "capture".to_string(),
                model: "capture-image".to_string(),
                images: vec![GeneratedImage {
                    bytes_base64: FAKE_IMAGE_PNG_BASE64.to_string(),
                    mime_type: "image/png".to_string(),
                    dimensions: None,
                    revised_prompt: Some("revised".to_string()),
                    watermark: Some("synthid".to_string()),
                    safety: None,
                }],
                provider_response_id: Some("resp-1".to_string()),
                usage: None,
                output_errors: Vec::new(),
            })
        }
    }

    let provider = Arc::new(CapturingProvider {
        captured: std::sync::Mutex::new(None),
    });
    let (config, _dir) = temp_config();
    let service = MediaGenerationService::new(vec![provider.clone()], config);

    let (seed_artifact, _) = service
        .store()
        .unwrap()
        .write_generated(&GeneratedMediaSpec {
            prompt: "seed",
            kind: MediaKind::Image,
            mime_type: "image/png",
            provider: "fake",
            bytes: b"abc",
            dimensions: None,
            duration_millis: None,
            generation: None,
        })
        .unwrap();

    let response = service
        .generate_image(MediaGenerationRequest {
            provider: Some("capture".to_string()),
            action: Some(ImageGenerationAction::Edit),
            input_artifacts: vec![seed_artifact.id.clone()],
            ..request("edit the seed")
        })
        .await
        .unwrap();

    let captured = provider.captured.lock().unwrap().clone().unwrap();
    assert!(captured.input_artifacts.is_empty());
    assert_eq!(captured.input_images.len(), 1);
    assert_eq!(captured.input_images[0].mime_type, "image/png");
    assert_eq!(
        captured.input_images[0].bytes_base64,
        base64::engine::general_purpose::STANDARD.encode(b"abc")
    );

    assert_eq!(response.revised_prompt.as_deref(), Some("revised"));
    assert_eq!(response.watermark.as_deref(), Some("synthid"));
    assert_eq!(response.provider_response_id.as_deref(), Some("resp-1"));
    let generation = response.outputs[0].artifact.generation.clone().unwrap();
    assert_eq!(generation.watermark.as_deref(), Some("synthid"));
    assert_eq!(generation.provider_response_id.as_deref(), Some("resp-1"));
}

#[tokio::test]
async fn media_generate_image_tool_returns_canonical_payload() {
    let (config, _dir) = temp_config();
    let service = Arc::new(MediaGenerationService::new(Vec::new(), config));
    let tool = MediaGenerateImageTool::new(service);

    let result = tool
        .execute(
            ToolExecutionContext::new("thread", "turn", PolicyMode::Default),
            ToolCall {
                id: "call".to_string(),
                name: "media_generate_image".to_string(),
                arguments: json!({ "prompt": "tiny", "provider": "fake" }),
                raw_arguments: "{}".to_string(),
                thread_id: "thread".to_string(),
                turn_id: "turn".to_string(),
            },
        )
        .await
        .unwrap();

    assert!(!result.is_error);
    assert_eq!(result.data["mediaArtifacts"][0]["kind"], "image");
    assert_eq!(result.data["mediaPreviews"][0]["strategy"], "thumbnail");
    assert_eq!(result.data["mediaGeneration"]["provider"], "fake");
    assert!(result.text.contains("generated 1 image artifact(s)"));
}

#[tokio::test]
async fn choosing_a_model_applies_to_later_requests_and_the_tool_description() {
    let (config, _dir) = temp_config();
    let service = Arc::new(MediaGenerationService::new(Vec::new(), config));
    let tool = MediaGenerateImageTool::new(service.clone());
    let described = |tool: &MediaGenerateImageTool| {
        tool.spec().parameters["properties"]["model"]["description"].to_string()
    };
    assert!(!described(&tool).contains("The user chose"));

    for (provider, model) in [("missing", "fake-image"), ("fake", "missing")] {
        assert!(service.check_selection(provider, model).is_err());
    }
    service.check_selection("fake", "fake-image").unwrap();
    service.set_default("fake".to_string(), "fake-image".to_string());

    assert!(described(&tool).contains("The user chose fake-image"));
    let response = service.generate_image(request("tiny")).await.unwrap();
    assert_eq!(response.provider, "fake");
    assert_eq!(response.model.as_deref(), Some("fake-image"));
}
