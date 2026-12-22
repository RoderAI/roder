use std::path::PathBuf;
use std::sync::Arc;

use roder_api::automations::AutomationRunState;
use roder_automations::AutomationSupervisorConfig;
use roder_core::Runtime;
use roder_protocol::AutomationsStatusResult;
use roder_tasks::{BackgroundRunner, BackgroundRunnerConfig, TaskExecutorRegistry};
use tokio::sync::{RwLock, broadcast};

use crate::automation_worker::AutomationTaskExecutor;
use crate::notifications;
use crate::server::AppServer;

use super::supervisor::start_app_server_automation_supervisor;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppServerFeatureConfig {
    pub automations: AutomationSupervisorConfig,
    pub workspace_registry_path: Option<PathBuf>,
    /// Shared shutdown and background-task policy for this app-server instance.
    pub lifecycle: roder_config::ResolvedLifecycleConfig,
}

impl AppServerFeatureConfig {
    pub fn from_config(config: Option<&roder_config::AppServerConfig>) -> Self {
        // Without an [app_server] section, use the same defaults as an empty one.
        let config = config.cloned().unwrap_or_default();
        Self {
            workspace_registry_path: None,
            lifecycle: roder_config::ResolvedLifecycleConfig::default(),
            automations: AutomationSupervisorConfig {
                enabled: config.automations.enabled,
                server_id: config.automations.server_id.clone(),
                server_role: config.automations.server_role.clone(),
                store_path: crate::handlers::commands::expand_tilde(&config.automations.store_path),
                tick_seconds: config.automations.tick_seconds,
                lease_seconds: config.automations.lease_seconds,
                max_due_per_tick: config.automations.max_due_per_tick,
                run_missed_on_startup: config.automations.run_missed_on_startup,
                read_api_when_disabled: config.automations.read_api_when_disabled,
                allowed_project_roots: config.automations.allowed_project_roots.clone(),
            },
        }
    }

    pub fn with_automations_enabled(mut self, enabled: bool) -> Self {
        self.automations.enabled = enabled;
        self
    }

    pub fn with_automation_server_id(mut self, server_id: impl Into<String>) -> Self {
        self.automations.server_id = server_id.into();
        self
    }

    pub fn with_automation_server_role(mut self, server_role: impl Into<String>) -> Self {
        self.automations.server_role = server_role.into();
        self
    }

    pub fn with_automation_store_path(mut self, store_path: impl Into<PathBuf>) -> Self {
        self.automations.store_path = store_path.into();
        self
    }

    pub fn with_workspace_registry_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.workspace_registry_path = Some(path.into());
        self
    }
}

impl AppServer {
    pub fn with_feature_config(
        runtime: Arc<Runtime>,
        feature_config: AppServerFeatureConfig,
    ) -> Self {
        let mut task_registry = TaskExecutorRegistry::default();
        for executor in &runtime.registry().task_executors {
            let _ = task_registry.register(Arc::clone(executor));
        }
        let _ = task_registry.register(Arc::new(AutomationTaskExecutor::new(
            Arc::clone(&runtime),
            feature_config.automations.clone(),
        )));
        let tasks = BackgroundRunner::new(
            task_registry,
            BackgroundRunnerConfig {
                auto_cancel_on_session_end: feature_config.lifecycle.cancel_tasks_on_session_end,
                process_grace_timeout: std::time::Duration::from_millis(
                    feature_config.lifecycle.process_grace_timeout_ms,
                ),
                process_kill_timeout: std::time::Duration::from_millis(
                    feature_config.lifecycle.process_kill_timeout_ms,
                ),
                max_completed_process_diagnostics: feature_config
                    .lifecycle
                    .max_completed_process_diagnostics,
                ..BackgroundRunnerConfig::default()
            },
        );
        let (protocol_notifications, _) = broadcast::channel(1024);
        if tokio::runtime::Handle::try_current().is_ok() {
            notifications::spawn_task_event_bridge(Arc::clone(&runtime), tasks.clone());
            notifications::spawn_runtime_event_handlers(Arc::clone(&runtime), tasks.clone());
            notifications::spawn_protocol_notification_bridge(
                Arc::clone(&runtime),
                protocol_notifications.clone(),
            );
        }
        let automation_supervisor = if tokio::runtime::Handle::try_current().is_ok() {
            start_app_server_automation_supervisor(
                tasks.clone(),
                feature_config.automations.clone(),
            )
            .ok()
            .flatten()
        } else {
            None
        };
        let workflows = crate::workflows::AppWorkflowService::new(Arc::clone(&runtime));
        let workspace_registry_path = feature_config
            .workspace_registry_path
            .clone()
            .unwrap_or_else(|| roder_config::config_dir().join("workspaces.json"));
        let workspace_files =
            crate::workspace_files::WorkspaceFileService::new(protocol_notifications.clone());
        Self {
            system_instructions: None,
            external_tool_executors: Arc::default(),
            runtime,
            agent_backend: None,
            workflows,
            tasks,
            persist_user_config: false,
            automatic_thread_titles: false,
            features: feature_config,
            automation_supervisor,
            protocol_threads: RwLock::new(std::collections::HashMap::new()),
            protocol_default_model: RwLock::new(None),
            protocol_thread_models: RwLock::new(std::collections::HashMap::new()),
            protocol_notifications,
            lifecycle_shutdown_drains: std::sync::atomic::AtomicUsize::new(0),
            lifecycle_clean_shutdowns: std::sync::atomic::AtomicUsize::new(0),
            lifecycle_deadline_exceeded: std::sync::atomic::AtomicUsize::new(0),
            lifecycle_persistence_failed: std::sync::atomic::AtomicUsize::new(0),
            lifecycle_shutdown_duration_ms_total: std::sync::atomic::AtomicUsize::new(0),
            workspaces: crate::workspaces::WorkspaceRegistry::new(workspace_registry_path),
            workspace_files,
            command_registry: tokio::sync::OnceCell::new(),
            node_identity: std::sync::OnceLock::new(),
            runtime_lease_supervisor: std::sync::Mutex::new(None),
            runtime_owner_release: tokio::sync::Mutex::new(()),
        }
    }

    pub fn with_automation_scheduler(
        runtime: Arc<Runtime>,
        automations: AutomationSupervisorConfig,
    ) -> Self {
        Self::with_feature_config(
            runtime,
            AppServerFeatureConfig {
                automations,
                ..AppServerFeatureConfig::default()
            },
        )
    }

    pub fn automation_status(&self) -> AutomationsStatusResult {
        let automations = &self.features.automations;
        let (active_runs, due_count, leased_count) = self
            .automation_store()
            .and_then(|store| {
                Ok((
                    store.count_runs_by_states(&[
                        AutomationRunState::Queued,
                        AutomationRunState::Running,
                    ])?,
                    store.count_occurrences_by_state("scheduled")?,
                    store.count_leases()?,
                ))
            })
            .unwrap_or((0, 0, 0));
        AutomationsStatusResult {
            scheduler_enabled: automations.enabled && self.automation_supervisor.is_some(),
            read_api_enabled: automations.enabled || automations.read_api_when_disabled,
            server_id: automations.server_id.clone(),
            server_role: automations.server_role.clone(),
            store_path: automations.store_path.display().to_string(),
            last_tick_at: None,
            next_tick_at: None,
            active_runs,
            due_count,
            leased_count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automations_supervisor_config_is_disabled_by_default() {
        let config = AppServerFeatureConfig::default();

        assert!(!config.automations.enabled);
        assert_eq!(config.automations.server_id, "desktop-main");
        assert_eq!(config.automations.server_role, "desktop");
        assert!(config.automations.read_api_when_disabled);
    }

    #[test]
    fn automation_store_is_usable_without_an_app_server_section() {
        let implicit = AppServerFeatureConfig::from_config(None);
        assert_eq!(
            implicit.automations.store_path,
            roder_config::config_dir().join("automations.sqlite3")
        );
        assert!(!implicit.automations.enabled);
        let mut config = roder_config::AppServerConfig::default();
        config.automations.store_path = "~/custom.sqlite3".into();
        let store = AppServerFeatureConfig::from_config(Some(&config))
            .automations
            .store_path;
        assert!(!store.starts_with("~"), "{}", store.display());
    }

    #[test]
    fn automations_supervisor_config_uses_roder_config_values() {
        let config = roder_config::AppServerConfig {
            automations: roder_config::AppServerAutomationsConfig {
                enabled: true,
                server_id: "server-a".to_string(),
                server_role: "desktop".to_string(),
                store_path: PathBuf::from("/tmp/automations.sqlite3"),
                tick_seconds: 5,
                lease_seconds: 30,
                max_due_per_tick: 2,
                run_missed_on_startup: false,
                read_api_when_disabled: true,
                allowed_project_roots: vec![PathBuf::from("/repo")],
            },
        };

        let resolved = AppServerFeatureConfig::from_config(Some(&config));

        assert!(resolved.automations.enabled);
        assert_eq!(resolved.automations.server_id, "server-a");
        assert_eq!(
            resolved.automations.store_path,
            PathBuf::from("/tmp/automations.sqlite3")
        );
        assert_eq!(resolved.automations.max_due_per_tick, 2);
        assert_eq!(
            resolved.automations.allowed_project_roots,
            vec![PathBuf::from("/repo")]
        );
    }
}
