use std::sync::Arc;

use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};

mod provider;

pub use provider::{OPENAI_IMAGES_PROVIDER_ID, OpenAiImagesConfig, OpenAiImagesProvider};

#[derive(Debug, Clone)]
pub struct OpenAiImagesExtension {
    config: OpenAiImagesConfig,
}

impl OpenAiImagesExtension {
    pub fn new(api_key: Option<String>) -> Self {
        Self {
            config: OpenAiImagesConfig::new(api_key),
        }
    }

    pub fn with_config(config: OpenAiImagesConfig) -> Self {
        Self { config }
    }
}

impl RoderExtension for OpenAiImagesExtension {
    fn manifest(&self) -> ExtensionManifest {
        let mut builder = ExtensionManifest::builder(
            "roder-ext-openai-images",
            "OpenAI GPT Image",
            env!("CARGO_PKG_VERSION"),
        )
        .description("OpenAI GPT Image generation and editing provider")
        .provides(ProvidedService::MediaGenerator(
            OPENAI_IMAGES_PROVIDER_ID.to_string(),
        ))
        .network_capability("api.openai.com");
        if self.config.api_key.is_some() {
            builder = builder.secret_capability("OPENAI_API_KEY");
        }
        builder.build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.media_generator_provider(Arc::new(OpenAiImagesProvider::new(self.config.clone())));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use roder_api::extension::RoderExtension;

    use super::*;

    #[test]
    fn manifest_exposes_openai_media_generator_without_key() {
        let manifest = OpenAiImagesExtension::new(None).manifest();

        assert_eq!(
            manifest.provides,
            vec![ProvidedService::MediaGenerator(
                OPENAI_IMAGES_PROVIDER_ID.to_string()
            )]
        );
        assert!(
            !manifest
                .required_capabilities
                .iter()
                .any(|capability| capability.id == "secret.read.OPENAI_API_KEY")
        );
    }

    #[test]
    fn manifest_requests_secret_capability_when_key_is_configured() {
        let manifest = OpenAiImagesExtension::new(Some("secret".to_string())).manifest();

        assert!(
            manifest
                .required_capabilities
                .iter()
                .any(|capability| capability.id == "secret.read.OPENAI_API_KEY")
        );
    }
}
