use std::sync::Arc;

use roder_api::catalog::PROVIDER_SYNTHETIC;
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};

use crate::provider::{SyntheticConfig, SyntheticInferenceEngine};

pub struct SyntheticExtension {
    config: SyntheticConfig,
}

impl SyntheticExtension {
    pub fn new(config: SyntheticConfig) -> Self {
        Self { config }
    }
}

impl RoderExtension for SyntheticExtension {
    fn manifest(&self) -> ExtensionManifest {
        let mut builder = ExtensionManifest::builder(
            "roder-ext-synthetic-provider",
            "Synthetic Provider",
            env!("CARGO_PKG_VERSION"),
        )
        .description(
            "Synthetic API-key inference provider using OpenAI-compatible Chat Completions",
        )
        .provides(ProvidedService::InferenceEngine(
            PROVIDER_SYNTHETIC.to_string(),
        ))
        .network_capability("api.synthetic.new");
        if self.config.api_key.is_some() {
            builder = builder.secret_capability("SYNTHETIC_API_KEY");
        }
        builder.build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.inference_engine(Arc::new(SyntheticInferenceEngine::new(self.config.clone())));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_exposes_synthetic_without_secret_until_configured() {
        let without_key = SyntheticExtension::new(SyntheticConfig::default()).manifest();
        assert_eq!(
            without_key.provides,
            vec![ProvidedService::InferenceEngine(
                PROVIDER_SYNTHETIC.to_string()
            )]
        );
        assert!(
            without_key
                .required_capabilities
                .iter()
                .any(|c| c.id == "network.api.synthetic.new")
        );
        assert!(
            !without_key
                .required_capabilities
                .iter()
                .any(|c| c.id == "secret.read.SYNTHETIC_API_KEY")
        );

        let with_key = SyntheticExtension::new(SyntheticConfig {
            api_key: Some("secret".to_string()),
            base_url: None,
        })
        .manifest();
        assert!(
            with_key
                .required_capabilities
                .iter()
                .any(|c| c.id == "secret.read.SYNTHETIC_API_KEY")
        );
    }
}
