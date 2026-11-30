use roder_api::extension::{ExtensionManifest, ExtensionRegistryBuilder, RoderExtension};
use roder_web_search::HttpSearchExtension;

use crate::client::{PerplexitySearchConfig, PerplexitySearchProvider};

pub struct PerplexitySearchExtension {
    inner: HttpSearchExtension<PerplexitySearchProvider>,
}

impl PerplexitySearchExtension {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self::with_config(PerplexitySearchConfig::new(api_key))
    }

    pub fn with_config(config: PerplexitySearchConfig) -> Self {
        Self {
            inner: HttpSearchExtension::with_config(config),
        }
    }
}

impl RoderExtension for PerplexitySearchExtension {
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
    fn manifest_and_install_declare_perplexity_tool_provider() {
        let extension = PerplexitySearchExtension::new("test-key");
        let manifest = extension.manifest();
        assert_eq!(manifest.id, "roder-ext-perplexity-search");
        assert_eq!(
            manifest.provides,
            vec![ProvidedService::ToolProvider(
                "perplexity-search".to_string()
            )]
        );

        let mut builder = ExtensionRegistryBuilder::new();
        extension.install(&mut builder).unwrap();
        let registry = builder.build().unwrap();
        assert_eq!(registry.tools.len(), 1);
        assert_eq!(registry.tools[0].id(), "perplexity-search");
    }
}
