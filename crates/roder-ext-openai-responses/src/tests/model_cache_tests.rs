use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use roder_api::catalog::PROVIDER_OPENROUTER;
use roder_api::inference::{InferenceEngine, InferenceProviderContext, ModelDescriptor};

use crate::engine::OpenAiResponsesEngine;
use crate::model_cache::{
    cached_models, discover_models, discover_models_for_provider, lazy_cached_models,
    save_cached_models,
};

/// These tests point the process-wide cache path at their own file.
static CACHE_ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn model(id: &str) -> ModelDescriptor {
    ModelDescriptor {
        id: id.to_string(),
        name: id.to_string(),
        context_window: None,
        default_reasoning: None,
        supported_reasoning: Vec::new(),
    }
}

#[tokio::test]
async fn lazy_models_refresh_in_background_and_back_off_after_failure() {
    let _env = CACHE_ENV.lock().await;
    let path = std::env::temp_dir().join(format!("roder-lazy-models-{}.json", std::process::id()));
    unsafe { std::env::set_var("RODER_MODELS_CACHE_PATH", &path) };
    // Another provider's entry in a shape we cannot read must survive.
    fs::write(&path, r#"{"providers":{"other":{"unknown":1}}}"#).unwrap();
    let url = "http://lazy.test";

    let (release, gate) = tokio::sync::oneshot::channel::<()>();
    let refresh = async move {
        gate.await?;
        Ok(vec![model("fresh")])
    };
    assert_eq!(lazy_cached_models("lazy", url, true, refresh), None);
    // A second call while the first is in flight must not start another.
    let duplicate = async { panic!("refreshed twice") };
    assert_eq!(lazy_cached_models("lazy", url, true, duplicate), None);
    release.send(()).unwrap();
    let models = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(entry) = cached_models("lazy", url) {
                break entry.models;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(models, vec![model("fresh")]);
    assert!(fs::read_to_string(&path).unwrap().contains("unknown"));

    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for _ in 0..3 {
        let calls = std::sync::Arc::clone(&calls);
        let failing = async move {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            anyhow::bail!("offline")
        };
        assert_eq!(lazy_cached_models("failing", url, true, failing), None);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    unsafe { std::env::remove_var("RODER_MODELS_CACHE_PATH") };
    let _ = fs::remove_file(path);
}

#[tokio::test]
async fn model_discovery_reads_models_endpoint() {
    let base_url = super::spawn_models_server(vec![(
        "/models",
        200,
        r#"{"data":[{"id":"custom-alpha","name":"Custom Alpha"}]}"#,
    )])
    .await;

    let models = discover_models(&base_url, Some("secret")).await.unwrap();

    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "custom-alpha");
    assert_eq!(models[0].name, "Custom Alpha");
}

#[tokio::test]
async fn openrouter_discovery_omits_retired_astra_routes() {
    let base_url = super::spawn_models_server(vec![(
        "/models",
        200,
        r#"{"data":[{"id":"openai/gpt-6-astra"},{"id":"openai/gpt-6.2-astra-pro:batch"},{"id":"openai/gpt-6.3-astra"}]}"#,
    )])
    .await;

    let models = discover_models_for_provider(PROVIDER_OPENROUTER, &base_url, None)
        .await
        .unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "openai/gpt-6.3-astra");
    assert_eq!(models[0].context_window, Some(1_050_000));
}

#[tokio::test]
async fn model_discovery_attaches_catalog_max_thinking_for_known_ids() {
    let base_url = super::spawn_models_server(vec![(
        "/models",
        200,
        r#"{"data":[{"id":"gpt-5.6-sol","name":"Sol From API"}]}"#,
    )])
    .await;

    let models = discover_models(&base_url, Some("secret")).await.unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "gpt-5.6-sol");
    let efforts: Vec<_> = models[0]
        .supported_reasoning
        .iter()
        .map(|effort| effort.effort.as_str())
        .collect();
    assert!(
        efforts.contains(&"max"),
        "known Sol discovery should expose max thinking; got {efforts:?}"
    );
    assert!(
        efforts.contains(&"ultra"),
        "known Sol discovery should expose ultra; got {efforts:?}"
    );
}

#[tokio::test]
async fn model_discovery_falls_back_to_v1_models_endpoint() {
    let base_url = super::spawn_models_server(vec![
        ("/models", 404, r#"{"error":"missing"}"#),
        (
            "/v1/models",
            200,
            r#"{"data":[{"id":"custom-v1","name":"Custom V1"}]}"#,
        ),
    ])
    .await;

    let models = discover_models(&base_url, None).await.unwrap();

    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "custom-v1");
}

#[tokio::test]
async fn model_discovery_preserves_openrouter_slash_ids_and_context_length() {
    let base_url = super::spawn_models_server(vec![(
        "/models",
        200,
        r#"{"data":[{"id":"x-ai/grok-4.6","name":"Grok 4.6","context_length":500000}]}"#,
    )])
    .await;

    let models = discover_models(&base_url, Some("secret")).await.unwrap();

    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "x-ai/grok-4.6");
    assert_eq!(models[0].name, "Grok 4.6");
    assert_eq!(models[0].context_window, Some(500_000));
}

#[tokio::test]
async fn model_discovery_offers_reasoning_efforts_for_uncatalogued_openrouter_routes() {
    let base_url = super::spawn_models_server(vec![(
        "/models",
        200,
        r#"{"data":[
            {"id":"vendor/thinker","name":"Thinker","context_length":131072,
             "supported_parameters":["tools","reasoning","include_reasoning"]},
            {"id":"vendor/plain","name":"Plain","context_length":65536,
             "supported_parameters":["tools","temperature"]}
        ]}"#,
    )])
    .await;

    let models = discover_models(&base_url, Some("secret")).await.unwrap();

    let thinker = models.iter().find(|m| m.id == "vendor/thinker").unwrap();
    assert_eq!(thinker.context_window, Some(131_072));
    assert_eq!(thinker.default_reasoning.as_deref(), Some("medium"));
    assert_eq!(
        thinker
            .supported_reasoning
            .iter()
            .map(|option| option.effort.as_str())
            .collect::<Vec<_>>(),
        vec!["none", "low", "medium", "high"]
    );
    let plain = models.iter().find(|m| m.id == "vendor/plain").unwrap();
    assert!(plain.supported_reasoning.is_empty());
    assert_eq!(plain.default_reasoning, None);
}

#[tokio::test]
async fn model_discovery_preserves_fireworks_account_scoped_ids() {
    let base_url = super::spawn_models_server(vec![(
        "/models",
        200,
        r#"{"data":[{"id":"accounts/fireworks/models/qwen3-235b-a22b","name":"Qwen3 235B A22B","context_length":131072}]}"#,
    )])
    .await;

    let models = discover_models(&base_url, Some("secret")).await.unwrap();

    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "accounts/fireworks/models/qwen3-235b-a22b");
    assert_eq!(models[0].name, "Qwen3 235B A22B");
    assert_eq!(models[0].context_window, Some(131_072));
}

#[tokio::test]
async fn custom_provider_list_models_returns_cached_models_without_waiting_for_refresh() {
    let _env = CACHE_ENV.lock().await;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let cache_file = std::env::temp_dir().join(format!(
        "roder-custom-models-cache-{}-{now}.json",
        std::process::id(),
    ));
    let cached_model = ModelDescriptor {
        id: "cached-custom-model".to_string(),
        name: "Cached Custom Model".to_string(),
        context_window: None,
        default_reasoning: None,
        supported_reasoning: Vec::new(),
    };
    unsafe {
        std::env::set_var("RODER_MODELS_CACHE_PATH", &cache_file);
        std::env::set_var("RODER_MODELS_CACHE_TTL_SECONDS", "0");
    }
    save_cached_models(
        "custom-provider",
        "http://127.0.0.1:9",
        std::slice::from_ref(&cached_model),
    )
    .unwrap();
    let engine = OpenAiResponsesEngine::new_custom_provider(
        Some("secret".to_string()),
        "custom-provider",
        "Custom Provider",
        "http://127.0.0.1:9",
        Default::default(),
    );

    let models = tokio::time::timeout(
        Duration::from_millis(100),
        engine.list_models(InferenceProviderContext {
            provider_id: "custom-provider",
        }),
    )
    .await
    .expect("cached custom model listing should not wait for background refresh")
    .unwrap();

    assert_eq!(models, vec![cached_model]);
    unsafe {
        std::env::remove_var("RODER_MODELS_CACHE_PATH");
        std::env::remove_var("RODER_MODELS_CACHE_TTL_SECONDS");
    }
    let _ = fs::remove_file(cache_file);
}
