use super::*;

#[tokio::test]
async fn media_methods_read_thumbnail_attach_and_delete_artifacts() {
    let root = std::env::temp_dir().join(format!("roder-media-e2e-{}", uuid::Uuid::new_v4()));
    unsafe {
        std::env::set_var("RODER_MEDIA_ARTIFACT_DIR", &root);
    }
    let store = MediaArtifactStore::new(&root);
    let (artifact, _) = store
        .write_generated(&GeneratedMediaSpec {
            prompt: "attach me",
            kind: MediaKind::Image,
            mime_type: "image/png",
            provider: "fake",
            bytes: b"abc",
            dimensions: Some(MediaDimensions {
                width: 1,
                height: 1,
            }),
            duration_millis: None,
            generation: None,
        })
        .unwrap();

    let runtime = Arc::new(
        Runtime::new(
            build_default_registry(isolated_default_registry_config()).unwrap(),
            Default::default(),
        )
        .unwrap(),
    );
    let client = start_server_with(runtime);

    let listed: MediaListResult = rpc_expect_ok(
        &client,
        "media/list",
        MediaListParams {
            thread_id: None,
            kind: Some(MediaKind::Image),
        },
    )
    .await;
    assert_eq!(listed.artifacts.len(), 1);

    let read: MediaReadResult = rpc_expect_ok(
        &client,
        "media/read",
        MediaReadParams {
            artifact_id: artifact.id.clone(),
            max_bytes: Some(1024),
        },
    )
    .await;
    assert_eq!(read.bytes_base64, "YWJj");

    let thumbnail: MediaThumbnailResult = rpc_expect_ok(
        &client,
        "media/thumbnail",
        MediaThumbnailParams {
            artifact_id: artifact.id.clone(),
        },
    )
    .await;
    assert_eq!(thumbnail.preview.artifact_id, artifact.id);

    let attach: MediaAttachToTurnResult = rpc_expect_ok(
        &client,
        "media/attachToTurn",
        MediaAttachToTurnParams {
            artifact_id: artifact.id.clone(),
        },
    )
    .await;
    assert_eq!(attach.attachment.data_url, "data:image/png;base64,YWJj");
    assert_eq!(
        attach.image.unwrap().image_url,
        "data:image/png;base64,YWJj"
    );

    let deleted: MediaDeleteResult = rpc_expect_ok(
        &client,
        "media/delete",
        MediaDeleteParams {
            artifact_id: artifact.id,
        },
    )
    .await;
    assert!(deleted.deleted);
}

#[tokio::test]
async fn media_image_generation_lists_providers_generates_reads_and_attaches() {
    let root =
        std::env::temp_dir().join(format!("roder-media-imagegen-e2e-{}", uuid::Uuid::new_v4()));
    let runtime = Arc::new(
        Runtime::new(
            build_default_registry(isolated_default_registry_config()).unwrap(),
            roder_core::RuntimeConfig {
                media_generation: roder_core::media_generation::RuntimeMediaGenerationConfig {
                    artifacts_dir: Some(root.clone()),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let client = start_server_with(runtime);

    // Provider listing includes the offline fake provider plus the installed
    // first-party providers (unconfigured without keys).
    let providers: MediaImageProvidersListResult =
        request(&client, "media/image/providers/list", None).await;
    assert!(providers.default_provider.is_empty());
    let ids: Vec<&str> = providers
        .providers
        .iter()
        .map(|provider| provider.id.as_str())
        .collect();
    assert!(ids.contains(&"openai"), "{ids:?}");
    assert!(ids.contains(&"google"), "{ids:?}");
    assert!(ids.contains(&"fake"), "{ids:?}");
    let openai = providers
        .providers
        .iter()
        .find(|provider| provider.id == "openai")
        .unwrap();
    assert!(
        openai
            .image_models
            .iter()
            .any(|model| model.id == "gpt-image-2.6-flare" && model.is_default)
    );

    // A chosen model becomes the default for later requests.
    for unusable in [
        serde_json::json!({ "provider": "fake", "model": "missing" }),
        serde_json::json!({ "provider": "missing", "model": "fake-image" }),
    ] {
        let error = request_error(&client, "settings/set_image_model", Some(unusable)).await;
        assert_eq!(error.code, -32602, "{}", error.message);
    }
    let _: serde_json::Value = request(
        &client,
        "settings/set_image_model",
        Some(serde_json::json!({ "provider": "fake", "model": "fake-image" })),
    )
    .await;
    let chosen: MediaImageProvidersListResult =
        request(&client, "media/image/providers/list", None).await;
    assert_eq!(chosen.default_provider, "fake");
    assert_eq!(chosen.default_model, "fake-image");
    let by_default: MediaImageGenerateResult = request(
        &client,
        "media/image/generate",
        Some(serde_json::json!({ "prompt": "no provider named" })),
    )
    .await;
    assert_eq!(by_default.response.provider, "fake");

    // Fake provider generates deterministic artifacts through public methods.
    let generated: MediaImageGenerateResult = request(
        &client,
        "media/image/generate",
        Some(serde_json::json!({
            "prompt": "two tiny images",
            "provider": "fake",
            "count": 2
        })),
    )
    .await;
    assert_eq!(generated.response.provider, "fake");
    assert_eq!(generated.response.outputs.len(), 2);
    let artifact = generated.response.outputs[0].artifact.clone();
    assert!(artifact.roder_owned);
    assert!(
        artifact
            .store_path
            .starts_with(&*root.display().to_string())
    );

    // Generated artifacts are readable and attachable through public methods.
    let read: MediaReadResult = request(
        &client,
        "media/read",
        Some(serde_json::json!({ "artifactId": artifact.id })),
    )
    .await;
    assert_eq!(read.artifact.id, artifact.id);
    assert!(!read.bytes_base64.is_empty());

    let attach: MediaAttachToTurnResult = request(
        &client,
        "media/attachToTurn",
        Some(serde_json::json!({ "artifactId": artifact.id })),
    )
    .await;
    assert!(
        attach
            .attachment
            .data_url
            .starts_with("data:image/png;base64,")
    );
    assert!(attach.image.is_some());

    // Unsupported options fail with clear errors.
    let too_many = request_error(
        &client,
        "media/image/generate",
        Some(serde_json::json!({ "prompt": "too many", "count": 99 })),
    )
    .await;
    assert!(
        too_many.message.contains("configured limit"),
        "{}",
        too_many.message
    );

    let missing_provider = request_error(
        &client,
        "media/image/generate",
        Some(serde_json::json!({ "prompt": "nope", "provider": "missing" })),
    )
    .await;
    assert!(
        missing_provider.message.contains("is not available"),
        "{}",
        missing_provider.message
    );

    // Live providers reject unsupported model-specific options before any
    // network call, so this stays offline.
    let bad_option = request_error(
        &client,
        "media/image/generate",
        Some(serde_json::json!({
            "prompt": "nope",
            "provider": "google",
            "model": "gemini-2.5-flash-image",
            "imageSize": "2K"
        })),
    )
    .await;
    assert!(
        bad_option.message.contains("imageSize is not supported"),
        "{}",
        bad_option.message
    );
}

/// The Gemini chat provider is not registered without a key, but its key can
/// still be saved for images.
#[tokio::test]
async fn a_saved_gemini_key_makes_google_images_usable_without_a_restart() {
    let _provider_guard = PROVIDER_TEST_LOCK.lock().await;
    let _config_guard = RODER_CONFIG_DIR_TEST_LOCK.lock().await;
    let dir = std::env::temp_dir().join(format!("roder-image-key-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let _credentials = without_provider_credentials(&dir);
    let registry = build_default_registry(isolated_default_registry_config()).unwrap();
    assert!(
        registry
            .inference_engines
            .iter()
            .all(|engine| engine.id() != "gemini")
    );
    let runtime = Arc::new(Runtime::new(registry, Default::default()).unwrap());
    let client = LocalAppClient::new(Arc::new(app_server(runtime).with_user_config_persistence()));
    let choice = serde_json::json!({ "provider": "google", "model": "gemini-nano-banana-3" });

    let error = request_error(&client, "settings/set_image_model", Some(choice.clone())).await;
    assert!(
        error.message.contains("needs an API key"),
        "{}",
        error.message
    );

    let _: ProviderConfigureResult = request(
        &client,
        "providers/configure",
        Some(serde_json::json!({ "provider": "gemini", "api_key": "saved" })),
    )
    .await;
    let _: serde_json::Value = request(&client, "settings/set_image_model", Some(choice)).await;

    let saved = std::fs::read_to_string(dir.join("config.toml")).unwrap();
    assert!(
        saved.contains("default_model = \"gemini-nano-banana-3\""),
        "{saved}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
