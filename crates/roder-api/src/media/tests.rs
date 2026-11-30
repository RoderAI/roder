use super::*;

fn image_artifact() -> MediaArtifact {
    MediaArtifact {
        id: "media-image-1".to_string(),
        kind: MediaKind::Image,
        mime_type: "image/png".to_string(),
        dimensions: Some(MediaDimensions {
            width: 1,
            height: 1,
        }),
        duration_millis: None,
        byte_size: 67,
        provider: "fake".to_string(),
        prompt_hash: "hash".to_string(),
        store_path: "/tmp/image.png".to_string(),
        thumbnail_path: Some("/tmp/image.thumb.png".to_string()),
        generation: None,
        created_at: OffsetDateTime::UNIX_EPOCH,
        roder_owned: true,
    }
}

#[test]
fn image_and_video_artifacts_serialize_as_camel_case_metadata() {
    let image = image_artifact();
    let video = MediaArtifact {
        kind: MediaKind::Video,
        mime_type: "video/mp4".to_string(),
        duration_millis: Some(1_000),
        ..image.clone()
    };

    let value = serde_json::to_value(&image).unwrap();
    assert_eq!(value["mimeType"], "image/png");
    assert_eq!(value["dimensions"]["width"], 1);
    assert_eq!(value["thumbnailPath"], "/tmp/image.thumb.png");
    assert!(value.get("generation").is_none());
    assert_eq!(serde_json::to_value(video).unwrap()["durationMillis"], 1000);
}

#[test]
fn minimum_text_to_image_request_decodes_from_legacy_arguments() {
    let request: MediaGenerationRequest =
        serde_json::from_value(serde_json::json!({ "prompt": "tiny" })).unwrap();
    assert_eq!(request.prompt, "tiny");
    assert!(request.provider.is_none());
    assert!(request.model.is_none());
    assert!(request.input_artifacts.is_empty());
    assert!(request.provider_options.is_none());

    let legacy: MediaGenerationRequest = serde_json::from_value(serde_json::json!({
        "prompt": "tiny",
        "model": "gpt-image-2",
        "outputPath": "/tmp/out.png"
    }))
    .unwrap();
    assert_eq!(legacy.model.as_deref(), Some("gpt-image-2"));
    assert_eq!(legacy.output_path.as_deref(), Some("/tmp/out.png"));
}

#[test]
fn image_edit_request_serializes_canonical_camel_case_fields() {
    let request = MediaGenerationRequest {
        prompt: "Make this screenshot look like a clean launch graphic".to_string(),
        provider: Some("openai".to_string()),
        model: Some("gpt-image-2".to_string()),
        action: Some(ImageGenerationAction::Edit),
        input_artifacts: vec!["media-image-123".to_string()],
        size: Some("1536x1024".to_string()),
        output_format: Some("png".to_string()),
        ..MediaGenerationRequest::default()
    };

    let value = serde_json::to_value(&request).unwrap();
    assert_eq!(value["provider"], "openai");
    assert_eq!(value["action"], "edit");
    assert_eq!(value["inputArtifacts"][0], "media-image-123");
    assert_eq!(value["size"], "1536x1024");
    assert_eq!(value["outputFormat"], "png");
    assert!(value.get("inputImages").is_none());
}

#[test]
fn google_style_request_serializes_aspect_ratio_and_image_size() {
    let request = MediaGenerationRequest {
        prompt: "A polished product hero image".to_string(),
        provider: Some("google".to_string()),
        model: Some("gemini-3-pro-image".to_string()),
        aspect_ratio: Some("16:9".to_string()),
        image_size: Some("2K".to_string()),
        ..MediaGenerationRequest::default()
    };

    let value = serde_json::to_value(&request).unwrap();
    assert_eq!(value["aspectRatio"], "16:9");
    assert_eq!(value["imageSize"], "2K");
}

#[test]
fn multi_output_response_round_trips_with_usage_and_metadata() {
    let artifact = image_artifact();
    let preview = MediaPreview {
        artifact_id: artifact.id.clone(),
        strategy: MediaPreviewStrategy::Thumbnail,
        thumbnail_path: None,
        fallback_label: "fake image/png".to_string(),
        warning: None,
    };
    let response = MediaGenerationResponse {
        provider: "openai".to_string(),
        model: Some("gpt-image-2".to_string()),
        outputs: vec![
            MediaGenerationOutput {
                artifact: artifact.clone(),
                preview: preview.clone(),
                revised_prompt: Some("a tiny test image".to_string()),
            },
            MediaGenerationOutput {
                artifact,
                preview,
                revised_prompt: None,
            },
        ],
        revised_prompt: Some("a tiny test image".to_string()),
        provider_response_id: Some("resp_123".to_string()),
        usage: Some(MediaGenerationUsage {
            input_tokens: Some(12),
            input_image_tokens: None,
            output_tokens: Some(4_160),
            total_tokens: Some(4_172),
        }),
        watermark: None,
        safety: None,
        output_errors: vec!["third output was rejected by moderation".to_string()],
    };

    let value = serde_json::to_value(&response).unwrap();
    assert_eq!(value["outputs"].as_array().unwrap().len(), 2);
    assert_eq!(value["outputs"][0]["revisedPrompt"], "a tiny test image");
    assert_eq!(value["providerResponseId"], "resp_123");
    assert_eq!(value["usage"]["totalTokens"], 4_172);
    assert_eq!(
        value["outputErrors"][0],
        "third output was rejected by moderation"
    );
    let round_trip: MediaGenerationResponse = serde_json::from_value(value).unwrap();
    assert_eq!(round_trip, response);
}

#[test]
fn partial_stream_preference_and_provider_options_round_trip() {
    let request: MediaGenerationRequest = serde_json::from_value(serde_json::json!({
        "prompt": "stream me",
        "provider": "openai",
        "partialImages": 2,
        "providerOptions": { "user": "roder-tests" }
    }))
    .unwrap();
    assert_eq!(request.partial_images, Some(2));
    assert_eq!(
        request
            .provider_options
            .as_ref()
            .and_then(|options| options.get("user"))
            .and_then(|value| value.as_str()),
        Some("roder-tests")
    );
}

#[test]
fn google_generation_metadata_persists_synthid_watermark() {
    let mut artifact = image_artifact();
    artifact.generation = Some(MediaGenerationMetadata {
        provider: "google".to_string(),
        model: Some("gemini-3.1-flash-image".to_string()),
        revised_prompt: None,
        watermark: Some("synthid".to_string()),
        safety: None,
        provider_response_id: None,
    });

    let value = serde_json::to_value(&artifact).unwrap();
    assert_eq!(value["generation"]["provider"], "google");
    assert_eq!(value["generation"]["watermark"], "synthid");
    let round_trip: MediaArtifact = serde_json::from_value(value).unwrap();
    assert_eq!(
        round_trip.generation.unwrap().watermark.as_deref(),
        Some("synthid")
    );
}

#[test]
fn openai_batch_metadata_round_trips() {
    let batch = ImageGenerationBatch {
        provider: "openai".to_string(),
        model: "gpt-image-2".to_string(),
        images: vec![GeneratedImage {
            bytes_base64: "iVBORw0KGgo=".to_string(),
            mime_type: "image/png".to_string(),
            dimensions: Some(MediaDimensions {
                width: 1024,
                height: 1024,
            }),
            revised_prompt: Some("a revised prompt".to_string()),
            watermark: None,
            safety: None,
        }],
        provider_response_id: Some("img_123".to_string()),
        usage: Some(MediaGenerationUsage {
            input_tokens: Some(10),
            input_image_tokens: Some(0),
            output_tokens: Some(1_056),
            total_tokens: Some(1_066),
        }),
        output_errors: Vec::new(),
    };

    let value = serde_json::to_value(&batch).unwrap();
    assert_eq!(value["images"][0]["revisedPrompt"], "a revised prompt");
    assert_eq!(value["usage"]["inputImageTokens"], 0);
    let round_trip: ImageGenerationBatch = serde_json::from_value(value).unwrap();
    assert_eq!(round_trip, batch);
}
