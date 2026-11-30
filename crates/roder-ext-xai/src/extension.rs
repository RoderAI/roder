use std::sync::Arc;

use roder_api::catalog::{PROVIDER_SUPERGROK, PROVIDER_XAI};
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};
use roder_ext_openai_responses::OpenAiResponsesEngine;

use crate::provider::SuperGrokEngine;

const DEFAULT_XAI_BASE_URL: &str = "https://api.x.ai/v1";

#[derive(Debug, Clone, Default)]
pub struct XaiConfig {
    /// Absent keys still register the engine; inference fails at call time.
    pub api_key: Option<String>,
    pub base_url: Option<String>,
}

pub struct XaiExtension {
    /**
     * `Some` when the build declares the xai API-key provider; SuperGrok
     * (OAuth) is provided regardless of the declaration.
     */
    api_key_provider: Option<XaiConfig>,
}

impl XaiExtension {
    pub fn new(api_key_provider: Option<XaiConfig>) -> Self {
        Self { api_key_provider }
    }
}

impl RoderExtension for XaiExtension {
    fn manifest(&self) -> ExtensionManifest {
        let mut builder = ExtensionManifest::builder(
            "roder-ext-xai",
            "xAI Grok Providers",
            env!("CARGO_PKG_VERSION"),
        )
        .description("xAI API-key and SuperGrok OAuth provider surfaces")
        .provides(ProvidedService::InferenceEngine(
            PROVIDER_SUPERGROK.to_string(),
        ))
        .network_capability("api.x.ai");
        if self.api_key_provider.is_some() {
            builder = builder
                .provides(ProvidedService::InferenceEngine(PROVIDER_XAI.to_string()))
                .secret_capability("XAI_API_KEY");
        }
        builder.build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.inference_engine(Arc::new(SuperGrokEngine));
        if let Some(config) = self.api_key_provider.as_ref() {
            registry.inference_engine(Arc::new(OpenAiResponsesEngine::new_with_config(
                config.api_key.clone(),
                PROVIDER_XAI,
                config
                    .base_url
                    .clone()
                    .unwrap_or_else(|| DEFAULT_XAI_BASE_URL.to_string()),
                Vec::new(),
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use roder_api::extension::RoderExtension;

    use super::*;

    #[test]
    fn manifest_exposes_supergrok_when_xai_is_undeclared() {
        let manifest = XaiExtension::new(None).manifest();

        assert_eq!(
            manifest.provides,
            vec![ProvidedService::InferenceEngine(
                PROVIDER_SUPERGROK.to_string()
            )]
        );
    }

    #[test]
    fn manifest_exposes_xai_when_declared_even_without_api_key() {
        let manifest = XaiExtension::new(Some(XaiConfig::default())).manifest();

        assert!(
            manifest
                .provides
                .contains(&ProvidedService::InferenceEngine(PROVIDER_XAI.to_string()))
        );
        assert!(
            manifest
                .required_capabilities
                .iter()
                .any(|capability| capability.id.as_str() == "secret.read.XAI_API_KEY")
        );
    }
}
