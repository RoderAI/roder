use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// How long a command that answers right away waits for MCP servers, so its
/// first turn has their tools. Slower servers join when they are ready.
const FIRST_CONNECT_WAIT: Duration = Duration::from_secs(20);

/// When to connect to the configured MCP servers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum McpStart {
    /// The command runs no turns.
    #[default]
    Skip,
    /// Open at once and add tools as servers answer.
    Background,
    /// Have the tools ready for the first turn.
    Wait,
}

pub(crate) fn resolve_effective_inference_router_config(
    existing: Option<&roder_config::InferenceRouterConfig>,
    auto_mode_requested: bool,
    baseline_provider: &str,
    baseline_model: &str,
) -> Option<roder_config::InferenceRouterConfig> {
    if auto_mode_requested || existing.is_none() {
        Some(auto_frontier_router_config(
            existing,
            baseline_provider,
            baseline_model,
        ))
    } else {
        existing.cloned()
    }
}

pub(crate) fn auto_frontier_router_config(
    existing: Option<&roder_config::InferenceRouterConfig>,
    baseline_provider: &str,
    baseline_model: &str,
) -> roder_config::InferenceRouterConfig {
    let mut cfg = existing.cloned().unwrap_or_default();
    cfg.enabled = true;
    if cfg
        .router
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_none()
    {
        cfg.router = Some("local".to_string());
    }
    if cfg.baseline_provider.is_none() || cfg.baseline_model.is_none() {
        cfg.baseline_provider = Some(baseline_provider.to_string());
        cfg.baseline_model = Some(baseline_model.to_string());
    }
    match &mut cfg.extension {
        serde_json::Value::Null => {
            cfg.extension = serde_json::json!({ "auto_frontier": true });
        }
        serde_json::Value::Object(map) => {
            map.entry("auto_frontier".to_string())
                .or_insert_with(|| serde_json::Value::Bool(true));
        }
        _ => {}
    }
    cfg
}

/// The extension that runs the configured MCP servers, or `None` when a
/// distribution brings its own fixed set.
pub(crate) async fn mcp_extension(
    existing: &roder_extension_host::ExtraExtensions,
    workspace: Option<PathBuf>,
    start: McpStart,
) -> Option<Arc<dyn roder_api::extension::RoderExtension>> {
    if existing
        .0
        .iter()
        .any(|ext| ext.manifest().id == "roder-ext-mcp")
    {
        return None;
    }
    let built_in = crate::compute::config().into_iter().collect();
    let manager = crate::mcp::manager(workspace, built_in);
    match start {
        McpStart::Skip => {}
        McpStart::Background => manager.start(),
        McpStart::Wait => {
            manager.start();
            manager.wait_until_settled(FIRST_CONNECT_WAIT).await;
        }
    }
    Some(Arc::new(roder_ext_mcp::McpManagerExtension(manager)))
}

#[cfg(test)]
mod tests {
    use super::resolve_effective_inference_router_config;

    #[test]
    fn enables_auto_frontier_by_default_when_config_is_unset() {
        let cfg = resolve_effective_inference_router_config(
            None,
            false,
            "claude-code",
            "claude-fable-5-2",
        )
        .expect("default router config should be enabled");

        assert!(cfg.enabled);
        assert_eq!(cfg.router.as_deref(), Some("local"));
        assert_eq!(cfg.baseline_provider.as_deref(), Some("claude-code"));
        assert_eq!(cfg.baseline_model.as_deref(), Some("claude-fable-5-2"));
        assert_eq!(
            cfg.extension["auto_frontier"],
            serde_json::Value::Bool(true)
        );
    }

    #[test]
    fn respects_explicitly_disabled_router_when_auto_mode_not_requested() {
        let existing = roder_config::InferenceRouterConfig {
            enabled: false,
            ..Default::default()
        };
        let cfg = resolve_effective_inference_router_config(
            Some(&existing),
            false,
            "claude-code",
            "claude-fable-5-2",
        )
        .expect("existing config should be preserved");

        assert!(!cfg.enabled);
    }

    #[test]
    fn forces_router_enabled_when_auto_mode_is_requested() {
        let existing = roder_config::InferenceRouterConfig {
            enabled: false,
            ..Default::default()
        };
        let cfg = resolve_effective_inference_router_config(
            Some(&existing),
            true,
            "claude-code",
            "claude-fable-5-2",
        )
        .expect("auto mode should enable router");

        assert!(cfg.enabled);
        assert_eq!(cfg.router.as_deref(), Some("local"));
        assert_eq!(cfg.baseline_provider.as_deref(), Some("claude-code"));
        assert_eq!(cfg.baseline_model.as_deref(), Some("claude-fable-5-2"));
    }
}
