use roder_api::extension::{ExtensionManifest, ExtensionRegistryBuilder, RoderExtension};
use roder_web_search::HttpSearchExtension;

use crate::client::{SyntheticSearchConfig, SyntheticSearchProvider};

pub struct SyntheticSearchExtension {
    inner: HttpSearchExtension<SyntheticSearchProvider>,
}

impl SyntheticSearchExtension {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self::with_config(SyntheticSearchConfig::new(api_key))
    }

    pub fn with_config(config: SyntheticSearchConfig) -> Self {
        Self {
            inner: HttpSearchExtension::with_config(config),
        }
    }
}

impl RoderExtension for SyntheticSearchExtension {
    fn manifest(&self) -> ExtensionManifest {
        self.inner.manifest()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        self.inner.install(registry)
    }
}

#[cfg(test)]
mod tests {
    use roder_api::extension::{ExtensionRegistryBuilder, ProvidedService, RoderExtension};

    use super::*;

    #[test]
    fn manifest_and_install_declare_synthetic_tool_provider() {
        let extension = SyntheticSearchExtension::new("test-key");
        let manifest = extension.manifest();
        assert_eq!(manifest.id, "roder-ext-synthetic-search");
        assert_eq!(
            manifest.provides,
            vec![ProvidedService::ToolProvider(
                "synthetic-search".to_string()
            )]
        );
        assert!(
            manifest
                .required_capabilities
                .iter()
                .any(|cap| cap.id == "network.api.synthetic.new")
        );
        assert!(
            manifest
                .required_capabilities
                .iter()
                .any(|cap| cap.id == "secret.read.SYNTHETIC_API_KEY")
        );

        let mut builder = ExtensionRegistryBuilder::new();
        extension.install(&mut builder).unwrap();
        let registry = builder.build().unwrap();
        assert_eq!(registry.tools.len(), 1);
        assert_eq!(registry.tools[0].id(), "synthetic-search");
    }
}
