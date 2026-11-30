use std::sync::Arc;

use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};

use crate::engine::OpenAiChatCompletionsEngine;

pub struct OpenAiChatCompletionsExtension {
    api_key: String,
}

impl OpenAiChatCompletionsExtension {
    pub fn new(api_key: String) -> Self {
        Self { api_key }
    }
}

impl RoderExtension for OpenAiChatCompletionsExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest::builder(
            "roder-ext-openai-chat-completions",
            "OpenAI Chat Completions",
            env!("CARGO_PKG_VERSION"),
        )
        .description("OpenAI Chat Completions Provider")
        .provides(ProvidedService::InferenceEngine(
            "openai-chat-completions".to_string(),
        ))
        .network_capability("api.openai.com")
        .secret_capability("OPENAI_API_KEY")
        .build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.inference_engine(Arc::new(OpenAiChatCompletionsEngine::new(
            self.api_key.clone(),
        )));
        Ok(())
    }
}
