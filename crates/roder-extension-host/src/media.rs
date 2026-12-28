#[cfg(any(feature = "images", all(feature = "memory", feature = "embeddings")))]
use std::sync::Arc;

#[cfg(all(feature = "memory", feature = "embeddings"))]
use roder_api::embeddings::EmbeddingProvider;
#[cfg(any(feature = "speech", feature = "embeddings", feature = "images"))]
use roder_api::extension::ExtensionRegistryBuilder;
#[cfg(all(feature = "memory", feature = "embeddings"))]
use roder_ext_google_embeddings::GoogleEmbeddingProvider;
#[cfg(feature = "embeddings")]
use roder_ext_google_embeddings::{
    DEFAULT_ENDPOINT as GOOGLE_EMBEDDINGS_DEFAULT_ENDPOINT, GoogleEmbeddingsConfig,
    GoogleEmbeddingsExtension,
};
#[cfg(feature = "images")]
use roder_ext_google_images::{GoogleImagesConfig, GoogleImagesExtension};
#[cfg(feature = "speech")]
use roder_ext_google_speech::{GoogleSpeechConfig, GoogleSpeechExtension};
#[cfg(all(feature = "memory", feature = "embeddings"))]
use roder_ext_openai_embeddings::OpenAiEmbeddingProvider;
#[cfg(feature = "embeddings")]
use roder_ext_openai_embeddings::OpenAiEmbeddingsExtension;
#[cfg(feature = "images")]
use roder_ext_openai_images::{OpenAiImagesConfig, OpenAiImagesExtension};
#[cfg(feature = "speech")]
use roder_ext_openai_speech::OpenAiSpeechExtension;
#[cfg(all(feature = "memory", feature = "embeddings"))]
use roder_ext_zeroentropy_embeddings::ZeroEntropyEmbeddingProvider;
#[cfg(feature = "embeddings")]
use roder_ext_zeroentropy_embeddings::{
    DEFAULT_ENDPOINT as ZEROENTROPY_EMBEDDINGS_DEFAULT_ENDPOINT, ZeroEntropyEmbeddingsConfig,
    ZeroEntropyEmbeddingsExtension, ZeroEntropyEncodingFormat, ZeroEntropyLatency,
};

#[cfg(any(feature = "speech", feature = "embeddings"))]
use crate::config::DefaultRegistryConfig;
#[cfg(any(feature = "embeddings", feature = "images"))]
use crate::config::env_nonempty;

#[cfg(feature = "speech")]
mod chatgpt;

#[cfg(feature = "speech")]
pub(crate) fn install_speech(
    builder: &mut ExtensionRegistryBuilder,
    config: &DefaultRegistryConfig,
) -> anyhow::Result<()> {
    builder.speech_transcriber(std::sync::Arc::new(chatgpt::ChatGptSpeech));
    builder.install(OpenAiSpeechExtension::new(
        config
            .openai_speech_api_key
            .clone()
            .or_else(|| config.openai_api_key.clone()),
    ))?;
    builder.install(GoogleSpeechExtension::new(GoogleSpeechConfig {
        access_token: config.google_speech_access_token.clone(),
        api_key: config.google_speech_api_key.clone(),
        project_id: config.google_speech_project_id.clone(),
        location: config
            .google_speech_location
            .clone()
            .unwrap_or_else(|| "global".to_string()),
        ..GoogleSpeechConfig::default()
    }))?;
    Ok(())
}

#[cfg(feature = "images")]
pub(crate) fn install_images(
    builder: &mut ExtensionRegistryBuilder,
    openai_api_key: Option<String>,
    gemini_api_key: Option<String>,
) -> anyhow::Result<()> {
    // First-party image generation providers. Installed whenever enabled
    // (default) so provider listings can show them; generation fails at call
    // time with an actionable error when no API key is configured. Live
    // network calls only happen when a turn or client explicitly requests
    // image generation from a live provider.
    if let Some(openai_images) = openai_images_config(openai_api_key) {
        builder.install(OpenAiImagesExtension::with_config(openai_images))?;
    }
    if let Some(google_images) = google_images_config(gemini_api_key) {
        builder.install(GoogleImagesExtension::with_config(google_images))?;
    }
    Ok(())
}

/// The OpenAI, Google and ZeroEntropy embedding providers, resolved once so
/// memory recall and the embedding extensions share the same settings.
#[cfg(feature = "embeddings")]
pub(crate) struct EmbeddingProviders {
    openai_key: Option<String>,
    google: GoogleEmbeddingsConfig,
    zeroentropy: ZeroEntropyEmbeddingsConfig,
}

#[cfg(feature = "embeddings")]
impl EmbeddingProviders {
    pub(crate) fn from_config(config: &DefaultRegistryConfig) -> Self {
        Self {
            openai_key: config
                .openai_api_key
                .clone()
                .or_else(|| env_nonempty("OPENAI_API_KEY")),
            google: google_embeddings_config(config.gemini_api_key.clone()),
            zeroentropy: zeroentropy_embeddings_config(),
        }
    }

    #[cfg(feature = "memory")]
    pub(crate) fn for_memory(&self) -> Option<Arc<dyn EmbeddingProvider>> {
        match selected_memory_embedding_provider_id().as_deref() {
            Some("google") => Some(Arc::new(GoogleEmbeddingProvider::new(self.google.clone()))),
            Some("zeroentropy") => Some(Arc::new(ZeroEntropyEmbeddingProvider::new(
                self.zeroentropy.clone(),
            ))),
            Some("openai") | None => self.openai_key.clone().map(|key| {
                Arc::new(OpenAiEmbeddingProvider::new(Some(key))) as Arc<dyn EmbeddingProvider>
            }),
            Some(_) => None,
        }
    }

    pub(crate) fn install(self, builder: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        match self.openai_key {
            Some(key) => builder.install(OpenAiEmbeddingsExtension::with_api_key(key))?,
            None => builder.install(OpenAiEmbeddingsExtension::from_env())?,
        }
        builder.install(GoogleEmbeddingsExtension::new(self.google))?;
        builder.install(ZeroEntropyEmbeddingsExtension::new(self.zeroentropy))
    }
}

#[cfg(all(feature = "memory", feature = "embeddings"))]
fn selected_memory_embedding_provider_id() -> Option<String> {
    if let Some(provider) = env_nonempty("RODER_MEMORY_EMBEDDING_PROVIDER") {
        return Some(provider);
    }
    roder_config::load_config()
        .ok()
        .and_then(|config| config.memories.unwrap_or_default().embedding_provider)
        .filter(|provider| !provider.trim().is_empty())
}

#[cfg(feature = "embeddings")]
fn google_embeddings_config(gemini_api_key: Option<String>) -> GoogleEmbeddingsConfig {
    let config = roder_config::load_config().unwrap_or_default();
    let provider_config = config.embedding_providers.get("google");
    let api_key = env_nonempty("RODER_GOOGLE_EMBEDDINGS_API_KEY")
        .or_else(|| {
            provider_config
                .and_then(|provider| provider.api_key_env.as_deref())
                .and_then(env_nonempty)
        })
        .or(gemini_api_key)
        .or_else(|| env_nonempty("GEMINI_API_TOKEN"))
        .or_else(|| env_nonempty("GEMINI_API_KEY"))
        .or_else(|| env_nonempty("GOOGLE_API_KEY"))
        .or_else(|| env_nonempty("GOOGLE_GENAI_API_KEY"))
        .or_else(|| env_nonempty("GOOGLE_AI_API_KEY"));
    let endpoint = env_nonempty("RODER_GOOGLE_EMBEDDINGS_ENDPOINT")
        .or_else(|| provider_config.and_then(|provider| provider.endpoint.clone()))
        .unwrap_or_else(|| GOOGLE_EMBEDDINGS_DEFAULT_ENDPOINT.to_string());
    GoogleEmbeddingsConfig { api_key, endpoint }
}

#[cfg(feature = "embeddings")]
fn zeroentropy_embeddings_config() -> ZeroEntropyEmbeddingsConfig {
    let config = roder_config::load_config().unwrap_or_default();
    let provider_config = config.embedding_providers.get("zeroentropy");
    let api_key = env_nonempty("RODER_ZEROENTROPY_API_KEY")
        .or_else(|| {
            provider_config
                .and_then(|provider| provider.api_key_env.as_deref())
                .and_then(env_nonempty)
        })
        .or_else(|| env_nonempty("ZEROENTROPY_API_KEY"));
    let endpoint = env_nonempty("RODER_ZEROENTROPY_EMBEDDINGS_ENDPOINT")
        .or_else(|| provider_config.and_then(|provider| provider.endpoint.clone()))
        .unwrap_or_else(|| ZEROENTROPY_EMBEDDINGS_DEFAULT_ENDPOINT.to_string());
    let encoding_format = provider_config
        .and_then(|provider| provider.encoding_format.as_deref())
        .and_then(parse_zeroentropy_encoding_format)
        .unwrap_or_default();
    let latency = provider_config
        .and_then(|provider| provider.latency.as_deref())
        .and_then(parse_zeroentropy_latency);
    ZeroEntropyEmbeddingsConfig {
        api_key,
        endpoint,
        encoding_format,
        latency,
    }
}

#[cfg(feature = "embeddings")]
fn parse_zeroentropy_encoding_format(value: &str) -> Option<ZeroEntropyEncodingFormat> {
    match value.trim().to_ascii_lowercase().as_str() {
        "float" => Some(ZeroEntropyEncodingFormat::Float),
        "base64" => Some(ZeroEntropyEncodingFormat::Base64),
        _ => None,
    }
}

#[cfg(feature = "embeddings")]
fn parse_zeroentropy_latency(value: &str) -> Option<ZeroEntropyLatency> {
    match value.trim().to_ascii_lowercase().as_str() {
        "fast" => Some(ZeroEntropyLatency::Fast),
        "slow" => Some(ZeroEntropyLatency::Slow),
        _ => None,
    }
}

/// Reads a key saved to user config after the registry was built.
#[cfg(feature = "images")]
fn saved_key(provider: &'static str) -> Arc<dyn Fn() -> Option<String> + Send + Sync> {
    Arc::new(move || roder_config::provider_api_key(provider))
}

#[cfg(feature = "images")]
fn image_provider_config(provider_id: &str) -> Option<roder_config::ImageProviderConfig> {
    roder_config::load_config()
        .unwrap_or_default()
        .media
        .as_ref()
        .and_then(|media| media.image_generation.as_ref())
        .and_then(|image_generation| image_generation.providers.get(provider_id))
        .cloned()
}

#[cfg(feature = "images")]
/// Returns `None` when the provider is explicitly disabled in
/// `[media.image_generation.providers.openai]`.
fn openai_images_config(openai_api_key: Option<String>) -> Option<OpenAiImagesConfig> {
    let provider_config = image_provider_config("openai");
    if provider_config
        .as_ref()
        .and_then(|provider| provider.enabled)
        == Some(false)
    {
        return None;
    }
    let api_key = provider_config
        .as_ref()
        .and_then(|provider| provider.api_key_env.as_deref())
        .and_then(env_nonempty)
        .or(openai_api_key)
        .or_else(|| env_nonempty("OPENAI_API_KEY"));
    let mut images_config = OpenAiImagesConfig::new(api_key).with_key_lookup(saved_key("openai"));
    if let Some(base_url) = env_nonempty("RODER_OPENAI_IMAGES_BASE_URL")
        .or_else(|| provider_config.and_then(|provider| provider.base_url))
    {
        images_config = images_config.with_base_url(base_url);
    }
    Some(images_config)
}

#[cfg(feature = "images")]
/// Returns `None` when the provider is explicitly disabled in
/// `[media.image_generation.providers.google]`.
fn google_images_config(gemini_api_key: Option<String>) -> Option<GoogleImagesConfig> {
    let provider_config = image_provider_config("google");
    if provider_config
        .as_ref()
        .and_then(|provider| provider.enabled)
        == Some(false)
    {
        return None;
    }
    let api_key = provider_config
        .as_ref()
        .and_then(|provider| provider.api_key_env.as_deref())
        .and_then(env_nonempty)
        .or(gemini_api_key)
        .or_else(|| env_nonempty("GEMINI_API_TOKEN"))
        .or_else(|| env_nonempty("GEMINI_API_KEY"))
        .or_else(|| env_nonempty("GOOGLE_API_KEY"));
    let mut images_config = GoogleImagesConfig::new(api_key).with_key_lookup(saved_key("gemini"));
    if let Some(base_url) = env_nonempty("RODER_GOOGLE_IMAGES_BASE_URL")
        .or_else(|| provider_config.and_then(|provider| provider.base_url))
    {
        images_config = images_config.with_base_url(base_url);
    }
    Some(images_config)
}
