use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLock};

use super::{ToolExecutor, ToolRegistry};

/// Tools that can be swapped while the registries holding them are in use.
///
/// Clones share one set, so a replacement reaches every registry it was added
/// to with [`ToolRegistry::register_live`]. Calls already running keep the
/// executor they started with.
#[derive(Default, Clone)]
pub struct LiveTools(Arc<RwLock<BTreeMap<String, Arc<dyn ToolExecutor>>>>);

impl LiveTools {
    /// Replaces the whole set with the tools in `registry`.
    pub fn replace(&self, registry: ToolRegistry) {
        let tools = registry.all();
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = tools;
    }

    pub(super) fn get(&self, name: &str) -> Option<Arc<dyn ToolExecutor>> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned()
    }

    pub(super) fn snapshot(&self) -> BTreeMap<String, Arc<dyn ToolExecutor>> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{ToolCall, ToolExecutionContext, ToolResult, ToolSpec};

    struct Named(&'static str, &'static str);

    #[async_trait::async_trait]
    impl ToolExecutor for Named {
        fn spec(&self) -> ToolSpec {
            ToolSpec {
                name: self.0.into(),
                description: self.1.into(),
                parameters: serde_json::json!({ "type": "object", "properties": {} }),
            }
        }

        async fn execute(
            &self,
            _: ToolExecutionContext,
            _: ToolCall,
        ) -> anyhow::Result<ToolResult> {
            unreachable!("only specs are read")
        }
    }

    fn registry(tools: &[(&'static str, &'static str)]) -> ToolRegistry {
        let mut registry = ToolRegistry::default();
        for (name, description) in tools {
            registry
                .register(Arc::new(Named(name, description)))
                .unwrap();
        }
        registry
    }

    fn names(registry: &ToolRegistry) -> Vec<String> {
        registry.specs().into_iter().map(|spec| spec.name).collect()
    }

    #[test]
    fn a_replacement_reaches_every_registry_holding_the_set() {
        let live = LiveTools::default();
        let mut parent = registry(&[("alpha", "fixed"), ("zeta", "fixed")]);
        parent.register_live(live.clone()).unwrap();
        let child = parent.clone();
        assert_eq!(names(&child), ["alpha", "zeta"]);

        live.replace(registry(&[("search", "first")]));
        for registry in [&parent, &child] {
            assert_eq!(names(registry), ["alpha", "search", "zeta"]);
        }

        live.replace(registry(&[("search", "second")]));
        assert_eq!(child.get("search").unwrap().spec().description, "second");

        live.replace(ToolRegistry::default());
        assert!(parent.get("search").is_none());
        assert_eq!(names(&child), ["alpha", "zeta"]);
    }

    #[test]
    fn a_fixed_tool_keeps_its_name() {
        let live = LiveTools::default();
        live.replace(registry(&[("search", "live")]));
        let mut fixed = registry(&[("search", "fixed")]);
        assert!(fixed.register_live(live.clone()).is_err());

        let mut late = registry(&[("search", "fixed")]);
        live.replace(ToolRegistry::default());
        late.register_live(live.clone()).unwrap();
        live.replace(registry(&[("search", "live")]));
        assert_eq!(late.get("search").unwrap().spec().description, "fixed");
        assert_eq!(late.specs()[0].description, "fixed");
    }
}
