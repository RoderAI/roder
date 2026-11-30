use std::sync::Arc;

use roder_api::catalog::PROVIDER_DEEPSEEK;
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};

use crate::provider::{DeepSeekConfig, DeepSeekInferenceEngine};

pub struct DeepSeekExtension {
    config: DeepSeekConfig,
}

impl DeepSeekExtension {
    pub fn new(config: DeepSeekConfig) -> Self {
        Self { config }
    }
}

impl RoderExtension for DeepSeekExtension {
    fn manifest(&self) -> ExtensionManifest {
        let mut builder = ExtensionManifest::builder(
            "roder-ext-deepseek-provider",
            "DeepSeek Platform Provider",
            env!("CARGO_PKG_VERSION"),
        )
        .description(
            "DeepSeek Platform API-key inference provider using OpenAI-compatible Chat Completions",
        )
        .provides(ProvidedService::InferenceEngine(
            PROVIDER_DEEPSEEK.to_string(),
        ))
        .network_capability("api.deepseek.com");
        if self.config.api_key.is_some() {
            builder = builder.secret_capability("DEEPSEEK_API_KEY");
        }
        builder.build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.inference_engine(Arc::new(DeepSeekInferenceEngine::new(self.config.clone())));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_exposes_deepseek_without_secret_until_configured() {
        let without_key = DeepSeekExtension::new(DeepSeekConfig::default()).manifest();
        assert_eq!(
            without_key.provides,
            vec![ProvidedService::InferenceEngine(
                PROVIDER_DEEPSEEK.to_string()
            )]
        );
        assert!(
            without_key
                .required_capabilities
                .iter()
                .any(|c| c.id == "network.api.deepseek.com")
        );
        assert!(
            !without_key
                .required_capabilities
                .iter()
                .any(|c| c.id == "secret.read.DEEPSEEK_API_KEY")
        );

        let with_key = DeepSeekExtension::new(DeepSeekConfig {
            api_key: Some("secret".to_string()),
            base_url: None,
        })
        .manifest();
        assert!(
            with_key
                .required_capabilities
                .iter()
                .any(|c| c.id == "secret.read.DEEPSEEK_API_KEY")
        );
    }
}
