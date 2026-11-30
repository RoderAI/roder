use std::sync::Arc;

use roder_api::capabilities::CapabilityRequest;
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};

pub mod provider;

pub use provider::OpenAiEmbeddingProvider;

pub struct OpenAiEmbeddingsExtension {
    api_key: Option<String>,
}

impl OpenAiEmbeddingsExtension {
    pub fn from_env() -> Self {
        Self {
            api_key: std::env::var("OPENAI_API_KEY").ok(),
        }
    }

    pub fn with_api_key(api_key: impl Into<String>) -> Self {
        Self {
            api_key: Some(api_key.into()),
        }
    }
}

impl RoderExtension for OpenAiEmbeddingsExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest::builder(
            "roder-ext-openai-embeddings",
            "OpenAI Embeddings",
            env!("CARGO_PKG_VERSION"),
        )
        .description("OpenAI text-embedding-3-large provider")
        .provides(ProvidedService::EmbeddingProvider("openai".to_string()))
        .network_capability("openai")
        .capability(CapabilityRequest::new("secrets.openai-api-key"))
        .build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.embedding_provider(Arc::new(OpenAiEmbeddingProvider::new(self.api_key.clone())));
        Ok(())
    }
}

pub fn extension() -> OpenAiEmbeddingsExtension {
    OpenAiEmbeddingsExtension::from_env()
}
