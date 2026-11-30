use std::sync::Arc;

use roder_api::extension::{ExtensionManifest, ExtensionRegistryBuilder, RoderExtension};
use roder_web_search::HttpSearchExtension;

use crate::client::{ParallelSearchConfig, ParallelSearchProvider};
use crate::tool::ParallelSearchContributor;

pub struct ParallelSearchExtension {
    inner: HttpSearchExtension<ParallelSearchProvider>,
}

impl ParallelSearchExtension {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self::with_config(ParallelSearchConfig::new(api_key))
    }

    pub fn with_config(config: ParallelSearchConfig) -> Self {
        Self {
            inner: HttpSearchExtension::with_config(config),
        }
    }
}

impl RoderExtension for ParallelSearchExtension {
    fn manifest(&self) -> ExtensionManifest {
        self.inner.manifest()
    }

    fn install(&self, registry: &mut ExtensionRegistryBuilder) -> anyhow::Result<()> {
        registry.tool_contributor(Arc::new(ParallelSearchContributor::new(
            self.inner.config().clone(),
        )?));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use roder_api::extension::{ExtensionRegistryBuilder, ProvidedService, RoderExtension};

    use super::*;

    #[test]
    fn manifest_and_install_declare_parallel_search_and_extract_tools() {
        let extension = ParallelSearchExtension::new("test-key");
        let manifest = extension.manifest();
        assert_eq!(manifest.id, "roder-ext-parallel-search");
        assert_eq!(
            manifest.provides,
            vec![ProvidedService::ToolProvider("parallel-search".to_string())]
        );

        let mut builder = ExtensionRegistryBuilder::new();
        extension.install(&mut builder).unwrap();
        let registry = builder.build().unwrap();
        assert_eq!(registry.tools.len(), 1);
        assert_eq!(registry.tools[0].id(), "parallel-search");

        let mut tool_registry = roder_api::tools::ToolRegistry::default();
        registry.tools[0].contribute(&mut tool_registry).unwrap();
        let names: Vec<_> = tool_registry.specs().into_iter().map(|s| s.name).collect();
        assert!(names.iter().any(|n| n == "parallel_search"));
        assert!(names.iter().any(|n| n == "parallel_extract"));
    }
}
