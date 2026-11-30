use std::sync::Arc;

use roder_api::extension::ToolProviderId;
use roder_api::tools::{ToolContributor, ToolExecutor, ToolRegistry};

/// Ergonomic wrapper around [`ToolRegistry`] that removes repeated
/// `registry.register(Arc::new(...))` boilerplate during tool contribution.
pub struct ToolRegistrar<'a> {
    registry: &'a mut ToolRegistry,
}

impl<'a> ToolRegistrar<'a> {
    pub fn new(registry: &'a mut ToolRegistry) -> Self {
        Self { registry }
    }

    /// Registers a concrete [`ToolExecutor`] by boxing it in an [`Arc`].
    pub fn register<T: ToolExecutor + 'static>(&mut self, tool: T) -> anyhow::Result<&mut Self> {
        self.registry.register(Arc::new(tool))?;
        Ok(self)
    }

    /// Registers a pre-boxed [`ToolExecutor`] handle.
    pub fn register_arc(&mut self, tool: Arc<dyn ToolExecutor>) -> anyhow::Result<&mut Self> {
        self.registry.register(tool)?;
        Ok(self)
    }

    /// Registers every [`ToolExecutor`] in `tools` in order.
    pub fn register_all(
        &mut self,
        tools: impl IntoIterator<Item = Arc<dyn ToolExecutor>>,
    ) -> anyhow::Result<&mut Self> {
        for tool in tools {
            self.registry.register(tool)?;
        }
        Ok(self)
    }

    /// Runs a grouped registration callback against this registrar.
    pub fn register_group(
        &mut self,
        register: impl FnOnce(&mut ToolRegistrar<'_>) -> anyhow::Result<()>,
    ) -> anyhow::Result<&mut Self> {
        register(self)?;
        Ok(self)
    }

    /// Returns a mutable reference to the underlying [`ToolRegistry`].
    pub fn registry(&mut self) -> &mut ToolRegistry {
        self.registry
    }
}

/// Registers every [`ToolExecutor`] in `tools` into `registry`.
pub fn register_tools(
    registry: &mut ToolRegistry,
    tools: impl IntoIterator<Item = Arc<dyn ToolExecutor>>,
) -> anyhow::Result<()> {
    ToolRegistrar::new(registry).register_all(tools)?;
    Ok(())
}

/// Reusable [`ToolContributor`] backed by a registration closure.
pub struct FnToolContributor<F> {
    id: ToolProviderId,
    register: F,
}

impl<F> FnToolContributor<F>
where
    F: Fn(&mut ToolRegistrar<'_>) -> anyhow::Result<()> + Send + Sync + 'static,
{
    pub fn new(id: impl Into<ToolProviderId>, register: F) -> Self {
        Self {
            id: id.into(),
            register,
        }
    }
}

impl<F> ToolContributor for FnToolContributor<F>
where
    F: Fn(&mut ToolRegistrar<'_>) -> anyhow::Result<()> + Send + Sync + 'static,
{
    fn id(&self) -> ToolProviderId {
        self.id.clone()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        let mut registrar = ToolRegistrar::new(registry);
        (self.register)(&mut registrar)
    }
}

/// Constructs a boxed [`ToolContributor`] from a provider id and registration callback.
pub fn fn_tool_contributor<F>(
    id: impl Into<ToolProviderId>,
    register: F,
) -> Arc<dyn ToolContributor>
where
    F: Fn(&mut ToolRegistrar<'_>) -> anyhow::Result<()> + Send + Sync + 'static,
{
    Arc::new(FnToolContributor::new(id, register))
}

/// Reusable [`ToolContributor`] backed by a static list of [`ToolExecutor`] handles.
#[derive(Clone)]
pub struct StaticToolContributor {
    id: ToolProviderId,
    tools: Vec<Arc<dyn ToolExecutor>>,
}

impl StaticToolContributor {
    pub fn new(
        id: impl Into<ToolProviderId>,
        tools: impl IntoIterator<Item = Arc<dyn ToolExecutor>>,
    ) -> Self {
        Self {
            id: id.into(),
            tools: tools.into_iter().collect(),
        }
    }
}

impl ToolContributor for StaticToolContributor {
    fn id(&self) -> ToolProviderId {
        self.id.clone()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        register_tools(registry, self.tools.iter().cloned())
    }
}

/// Constructs a boxed [`ToolContributor`] from a provider id and static tool handles.
pub fn static_tool_contributor(
    id: impl Into<ToolProviderId>,
    tools: impl IntoIterator<Item = Arc<dyn ToolExecutor>>,
) -> Arc<dyn ToolContributor> {
    Arc::new(StaticToolContributor::new(id, tools))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EchoTool;

    #[test]
    fn fn_tool_contributor_registers_tools_with_provider_id() {
        let contributor = fn_tool_contributor("custom-fn-provider", |registrar| {
            registrar.register(EchoTool)?;
            Ok(())
        });
        assert_eq!(contributor.id(), "custom-fn-provider");

        let mut registry = ToolRegistry::default();
        contributor.contribute(&mut registry).unwrap();
        assert!(registry.get("echo").is_some());
    }

    #[test]
    fn static_tool_contributor_registers_tools_and_is_reusable() {
        let contributor = static_tool_contributor(
            "custom-static-provider",
            [Arc::new(EchoTool) as Arc<dyn ToolExecutor>],
        );
        assert_eq!(contributor.id(), "custom-static-provider");

        let mut first = ToolRegistry::default();
        contributor.contribute(&mut first).unwrap();
        assert!(first.get("echo").is_some());

        let mut second = ToolRegistry::default();
        contributor.contribute(&mut second).unwrap();
        assert!(second.get("echo").is_some());
    }

    #[test]
    fn registrar_propagates_duplicate_registration_errors() {
        let mut registry = ToolRegistry::default();
        let mut registrar = ToolRegistrar::new(&mut registry);
        registrar.register(EchoTool).unwrap();
        let err = registrar
            .register(EchoTool)
            .err()
            .expect("duplicate should fail");
        assert!(err.to_string().contains("echo"));
    }
}
