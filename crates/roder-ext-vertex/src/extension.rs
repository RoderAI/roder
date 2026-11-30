use std::sync::Arc;

use roder_api::extension::{
    ExtensionManifest, ExtensionRegistryBuilder, ProvidedService, RoderExtension,
};

use crate::provider::{VERTEX_PROVIDER_ID, VertexConfig, VertexEngine};

pub struct VertexExtension {
    /// Empty credential fields still register the engine; inference fails at
    /// call time naming the credential env vars.
    config: VertexConfig,
}

impl VertexExtension {
    pub fn new(config: VertexConfig) -> Self {
        Self { config }
    }
}

impl RoderExtension for VertexExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest::builder(
            "roder-ext-vertex",
            "Vertex AI Provider",
            env!("CARGO_PKG_VERSION"),
        )
        .description("Google Vertex AI Inference Provider")
        .provides(ProvidedService::InferenceEngine(
            VERTEX_PROVIDER_ID.to_string(),
        ))
        .network_capability("api.vertexai")
        .secret_capability("GOOGLE_APPLICATION_CREDENTIALS")
        .secret_capability("VERTEX_CREDENTIALS_JSON")
        .build()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.inference_engine(Arc::new(VertexEngine::new(self.config.clone())));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_provides_vertex_engine_and_credential_capabilities() {
        let manifest = VertexExtension::new(VertexConfig::default()).manifest();

        assert_eq!(
            manifest.provides,
            vec![ProvidedService::InferenceEngine("vertex".to_string())]
        );
        for capability in [
            "network.api.vertexai",
            "secret.read.GOOGLE_APPLICATION_CREDENTIALS",
            "secret.read.VERTEX_CREDENTIALS_JSON",
        ] {
            assert!(
                manifest
                    .required_capabilities
                    .iter()
                    .any(|request| request.id.as_str() == capability),
                "missing {capability}"
            );
        }
    }
}
