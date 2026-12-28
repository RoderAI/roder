use std::sync::Arc;

use roder_api::catalog::PROVIDER_RODER_CLOUD;
use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};

use crate::engine::RoderCloudEngine;

#[derive(Debug, Clone, Default)]
pub struct RoderCloudConfig {
    /// A `roder_` API key set at startup. Without one, the key saved by signing in is used.
    pub api_key: Option<String>,
    /// API base URL including `/v1`; defaults to `{web_url}/v1`.
    pub base_url: Option<String>,
    /// The Roder Cloud site; defaults to `https://roder.cloud`.
    pub web_url: Option<String>,
}

pub struct RoderCloudExtension {
    config: RoderCloudConfig,
}

impl RoderCloudExtension {
    pub fn new(config: RoderCloudConfig) -> Self {
        Self { config }
    }
}

impl RoderExtension for RoderCloudExtension {
    fn manifest(&self) -> ExtensionManifest {
        let mut builder = ExtensionManifest::builder(
            "roder-ext-roder-cloud-provider",
            "Roder Cloud Provider",
            env!("CARGO_PKG_VERSION"),
        )
        .description("roder.cloud hosted inference provider")
        .provides(ProvidedService::InferenceEngine(
            PROVIDER_RODER_CLOUD.to_string(),
        ))
        .network_capability("roder.cloud");
        if self.config.api_key.is_some() {
            builder = builder.secret_capability("RODER_CLOUD_API_KEY");
        }
        builder.build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        // A key that was read from the saved config must stop working after signing out.
        let saved = roder_config::provider_api_key(PROVIDER_RODER_CLOUD);
        let explicit = self.config.api_key.clone().filter(|_| saved.is_none());
        registry.inference_engine(Arc::new(RoderCloudEngine::new(
            Arc::new(move || crate::auth::api_key().or_else(|| explicit.clone())),
            self.config.base_url.clone(),
            self.config.web_url.clone(),
        )));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use roder_api::extension::RoderExtension;

    use super::*;

    #[test]
    fn manifest_exposes_roder_cloud_without_api_key() {
        let manifest = RoderCloudExtension::new(RoderCloudConfig::default()).manifest();

        assert_eq!(
            manifest.provides,
            vec![ProvidedService::InferenceEngine(
                PROVIDER_RODER_CLOUD.to_string()
            )]
        );
        assert!(
            !manifest
                .required_capabilities
                .iter()
                .any(|capability| capability.id == "secret.read.RODER_CLOUD_API_KEY")
        );
    }

    #[test]
    fn manifest_declares_secret_capability_when_api_key_is_configured() {
        let manifest = RoderCloudExtension::new(RoderCloudConfig {
            api_key: Some("roder_secret".to_string()),
            ..RoderCloudConfig::default()
        })
        .manifest();

        assert!(
            manifest
                .required_capabilities
                .iter()
                .any(|capability| capability.id == "secret.read.RODER_CLOUD_API_KEY")
        );
    }
}
