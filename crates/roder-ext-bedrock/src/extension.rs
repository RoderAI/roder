use std::sync::Arc;

use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};

use crate::auth::BedrockConfig;
use crate::provider::{BEDROCK_PROVIDER_ID, BedrockEngine};

/// First-party Roder extension registering the `"bedrock"` inference engine.
pub struct BedrockExtension {
    config: BedrockConfig,
}

impl BedrockExtension {
    pub fn new(config: BedrockConfig) -> Self {
        Self { config }
    }
}

impl Default for BedrockExtension {
    fn default() -> Self {
        Self::new(BedrockConfig::from_env())
    }
}

impl RoderExtension for BedrockExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest::builder(
            "roder-ext-bedrock",
            "Amazon Bedrock Provider",
            env!("CARGO_PKG_VERSION"),
        )
        .description("Amazon Bedrock ConverseStream inference with AWS SigV4 and bearer API keys")
        .provides(ProvidedService::InferenceEngine(
            BEDROCK_PROVIDER_ID.to_string(),
        ))
        .network_capability("bedrock-runtime.amazonaws.com")
        .secret_capability("AWS_BEARER_TOKEN_BEDROCK")
        .secret_capability("AWS_SECRET_ACCESS_KEY")
        .build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.inference_engine(Arc::new(BedrockEngine::new(self.config.clone())));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_provides_bedrock_engine_and_capabilities() {
        let manifest = BedrockExtension::new(BedrockConfig::default()).manifest();
        assert_eq!(
            manifest.provides,
            vec![ProvidedService::InferenceEngine("bedrock".to_string())]
        );
        for cap in [
            "network.bedrock-runtime.amazonaws.com",
            "secret.read.AWS_BEARER_TOKEN_BEDROCK",
            "secret.read.AWS_SECRET_ACCESS_KEY",
        ] {
            assert!(
                manifest
                    .required_capabilities
                    .iter()
                    .any(|req| req.id.as_str() == cap),
                "missing {cap}"
            );
        }
    }
}
