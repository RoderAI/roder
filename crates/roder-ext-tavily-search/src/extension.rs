use roder_api::extension::{ExtensionManifest, ExtensionRegistryBuilder, RoderExtension};
use roder_web_search::HttpSearchExtension;

use crate::client::{TavilySearchConfig, TavilySearchProvider};

pub struct TavilySearchExtension {
    inner: HttpSearchExtension<TavilySearchProvider>,
}

impl TavilySearchExtension {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self::with_config(TavilySearchConfig::new(api_key))
    }

    pub fn with_config(config: TavilySearchConfig) -> Self {
        Self {
            inner: HttpSearchExtension::with_config(config),
        }
    }
}

impl RoderExtension for TavilySearchExtension {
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
    fn manifest_and_install_declare_tavily_tool_provider() {
        let extension = TavilySearchExtension::new("test-key");
        let manifest = extension.manifest();
        assert_eq!(manifest.id, "roder-ext-tavily-search");
        assert_eq!(
            manifest.provides,
            vec![ProvidedService::ToolProvider("tavily-search".to_string())]
        );

        let mut builder = ExtensionRegistryBuilder::new();
        extension.install(&mut builder).unwrap();
        let registry = builder.build().unwrap();
        assert_eq!(registry.tools.len(), 1);
        assert_eq!(registry.tools[0].id(), "tavily-search");
    }
}
