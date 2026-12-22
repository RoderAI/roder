use roder_api::inference::HostedWebSearchMode;
use roder_core::{Runtime, RuntimeDrainOutcome};
use roder_protocol::*;
use roder_tasks::BackgroundDrainOutcome;
use std::sync::atomic::Ordering;

use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error, invalid_params};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .no_params("initialize", |s| Box::pin(s.handle_initialize()))
        .typed("runtime/drain", |s, p| Box::pin(s.handle_runtime_drain(p)))
        .typed("lifecycle/metrics", |s, p| {
            Box::pin(s.handle_lifecycle_metrics(p))
        })
        .no_params("node/status", |s| Box::pin(s.handle_node_status()))
        .no_params("settings/get", |s| Box::pin(s.handle_settings_get()))
        .typed("settings/set_model_context_window", |s, p| {
            Box::pin(s.handle_settings_set_model_context_window(p))
        })
        .typed("settings/set_web_search", |s, p| {
            Box::pin(s.handle_settings_set_web_search(p))
        })
        .typed("settings/set_search_index", |s, p| {
            Box::pin(s.handle_settings_set_search_index(p))
        })
        .typed("settings/set_shell", |s, p| {
            Box::pin(s.handle_settings_set_shell(p))
        })
        .typed("settings/set_default_mode", |s, p| {
            Box::pin(s.handle_settings_set_default_mode(p))
        })
        .typed("settings/set_file_backed_dynamic_context", |s, p| {
            Box::pin(s.handle_settings_set_file_backed_dynamic_context(p))
        });
}

impl AppServer {
    pub async fn idle_for_update(&self) -> bool {
        if self.runtime.active_turn_count().await != 0
            || !self.tasks.processes().list(false).await.is_empty()
            || self.tasks.list().await.iter().any(|t| {
                matches!(
                    t.state,
                    roder_api::tasks::TaskState::Queued | roder_api::tasks::TaskState::Running
                )
            })
        {
            return false;
        }
        if let Some(backend) = &self.agent_backend {
            return !backend.has_work_for_update().await;
        }
        true
    }

    async fn handle_node_status(&self) -> Result<serde_json::Value, JsonRpcError> {
        let result = roder_protocol::agent_node::NodeStatusResult {
            served: self.node_identity.get().is_some(),
            node: self.node_identity.get().cloned(),
        };
        serde_json::to_value(result).map_err(internal_error)
    }

    async fn handle_initialize(&self) -> Result<serde_json::Value, JsonRpcError> {
        let cfg = self.runtime.status().await;
        Ok(serde_json::to_value(InitializeResult {
            backend: roder_api::BACKEND_RODER.to_string(),
            backend_capabilities: None,
            provider: cfg.default_provider,
            model: cfg.default_model,
            cwd: std::env::current_dir()
                .ok()
                .map(|path| path.display().to_string()),
        })
        .unwrap())
    }

    async fn handle_runtime_drain(
        &self,
        params: RuntimeDrainParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let timeout_ms = params
            .timeout_ms
            .unwrap_or(self.features.lifecycle.shutdown_drain_timeout_ms)
            .clamp(1, roder_config::MAX_LIFECYCLE_SHUTDOWN_DRAIN_TIMEOUT_MS);
        let result = self
            .drain_runtime(std::time::Duration::from_millis(timeout_ms))
            .await;
        Ok(serde_json::to_value(result).unwrap())
    }

    async fn handle_lifecycle_metrics(
        &self,
        _params: LifecycleMetricsParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        Ok(serde_json::to_value(LifecycleMetricsResult {
            metrics: self.lifecycle_metrics(),
        })
        .unwrap())
    }

    /// Returns redacted lifecycle counters for this app-server process. Combined
    /// drain outcome fields reflect runtime plus owned background task/process
    /// cleanup; remaining provider and restart fields come from the runtime.
    pub fn lifecycle_metrics(&self) -> roder_api::lifecycle::LifecycleMetricsSnapshot {
        let mut metrics = self.runtime.lifecycle_metrics();
        metrics.shutdown_drain_count =
            self.lifecycle_shutdown_drains.load(Ordering::Acquire) as u64;
        metrics.clean_shutdown_count =
            self.lifecycle_clean_shutdowns.load(Ordering::Acquire) as u64;
        metrics.deadline_exceeded_count =
            self.lifecycle_deadline_exceeded.load(Ordering::Acquire) as u64;
        metrics.persistence_failed_count =
            self.lifecycle_persistence_failed.load(Ordering::Acquire) as u64;
        metrics.shutdown_drain_duration_ms_total = self
            .lifecycle_shutdown_duration_ms_total
            .load(Ordering::Acquire) as u64;
        metrics
    }

    /// Local embedders use this after restoring their terminal. It shares the
    /// same bounded coordinator as the explicit `runtime/drain` JSON-RPC
    /// method without forcing an in-process client through serialization. Turn
    /// cleanup and app-server-owned background task/process cleanup run in
    /// parallel against the same deadline.
    pub async fn drain_runtime(&self, timeout: std::time::Duration) -> RuntimeDrainResult {
        let started_at = tokio::time::Instant::now();
        let (turn_outcome, background_outcome) = tokio::join!(
            self.runtime.drain_active_turns(timeout),
            self.tasks
                .drain(timeout, Some("app-server shutdown drain".to_string()),),
        );
        let result = Self::runtime_drain_result(turn_outcome, background_outcome);
        self.lifecycle_shutdown_drains
            .fetch_add(1, Ordering::AcqRel);
        self.lifecycle_shutdown_duration_ms_total.fetch_add(
            started_at.elapsed().as_millis().min(usize::MAX as u128) as usize,
            Ordering::AcqRel,
        );
        match result.status {
            RuntimeDrainStatus::Clean => {
                self.lifecycle_clean_shutdowns
                    .fetch_add(1, Ordering::AcqRel);
            }
            RuntimeDrainStatus::DeadlineExceeded => {
                self.lifecycle_deadline_exceeded
                    .fetch_add(1, Ordering::AcqRel);
            }
            RuntimeDrainStatus::PersistenceFailed => {
                self.lifecycle_persistence_failed
                    .fetch_add(1, Ordering::AcqRel);
            }
        }
        result
    }

    fn runtime_drain_result(
        turn_outcome: RuntimeDrainOutcome,
        background_outcome: BackgroundDrainOutcome,
    ) -> RuntimeDrainResult {
        let (mut status, interrupted_turn_ids, remaining_turn_ids) = match turn_outcome {
            RuntimeDrainOutcome::Clean {
                interrupted_turn_ids,
            } => (RuntimeDrainStatus::Clean, interrupted_turn_ids, Vec::new()),
            RuntimeDrainOutcome::DeadlineExceeded {
                interrupted_turn_ids,
                remaining_turn_ids,
            } => (
                RuntimeDrainStatus::DeadlineExceeded,
                interrupted_turn_ids,
                remaining_turn_ids,
            ),
            RuntimeDrainOutcome::PersistenceFailed {
                interrupted_turn_ids,
                remaining_turn_ids,
            } => (
                RuntimeDrainStatus::PersistenceFailed,
                interrupted_turn_ids,
                remaining_turn_ids,
            ),
        };
        if !background_outcome.is_clean() {
            status = RuntimeDrainStatus::DeadlineExceeded;
        }
        RuntimeDrainResult {
            status,
            interrupted_turn_ids,
            remaining_turn_ids,
            quiesced_task_ids: background_outcome.quiesced_task_ids,
            cancelled_task_ids: background_outcome.cancelled_task_ids,
            stopped_process_ids: background_outcome.stopped_process_ids,
            remaining_process_ids: background_outcome.remaining_process_ids,
        }
    }

    pub(crate) async fn handle_settings_get(&self) -> Result<serde_json::Value, JsonRpcError> {
        let cfg = self.runtime.status().await;
        Ok(serde_json::to_value(SettingsGetResult {
            model_context_window: cfg.model_context_window,
            web_search: web_search_settings(cfg.hosted_web_search.mode),
            search_index: SearchIndexSettings {
                enabled: roder_search::search_index_enabled(),
            },
            shell: shell_settings(&cfg.command_shell),
            default_backend: self
                .agent_backend
                .as_ref()
                .map(|backend| backend.backend_id().to_string())
                .unwrap_or_else(|| roder_api::BACKEND_RODER.to_string()),
            default_provider: cfg.default_provider.clone(),
            default_model: cfg.default_model.clone(),
            default_reasoning: Runtime::effective_reasoning_for_config(&cfg),
            default_mode: cfg.policy_mode,
            agent_swarm_mode: cfg.agent_swarm_mode,
            ultra_mode: cfg.ultra_mode,
            file_backed_dynamic_context: cfg.file_backed_dynamic_context,
        })
        .unwrap())
    }

    async fn handle_settings_set_web_search(
        &self,
        params: SettingsSetWebSearchParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        if let Some(provider) = params
            .external_provider
            .as_deref()
            .map(str::trim)
            .filter(|provider| !provider.is_empty())
        {
            if !roder_extension_host::web_search_provider_built_in(provider) {
                return Err(invalid_params(format!(
                    "web search provider {provider:?} is not built into this Roder distribution"
                )));
            }
            if !self.persist_user_config {
                return Err(internal_error(
                    "web search provider persistence is disabled for this app-server",
                ));
            }
            roder_config::save_web_search_external_provider(
                provider,
                params.external_api_key.as_deref(),
            )
            .map_err(invalid_params)?;
            let cfg = self.runtime.status().await;
            return Ok(serde_json::to_value(SettingsSetWebSearchResult {
                web_search: web_search_settings(cfg.hosted_web_search.mode),
            })
            .unwrap());
        }
        if params.external_api_key.is_some() {
            return Err(invalid_params(
                "external_api_key requires external_provider",
            ));
        }
        let cfg = self
            .runtime
            .set_hosted_web_search(params.mode)
            .await
            .map_err(internal_error)?;
        if self.persist_user_config {
            roder_config::save_web_search_mode(web_search_mode_config_value(
                cfg.hosted_web_search.mode,
            ))
            .map_err(internal_error)?;
        }
        Ok(serde_json::to_value(SettingsSetWebSearchResult {
            web_search: web_search_settings(cfg.hosted_web_search.mode),
        })
        .unwrap())
    }

    async fn handle_settings_set_search_index(
        &self,
        params: SettingsSetSearchIndexParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        roder_search::set_search_index_enabled(params.enabled);
        if self.persist_user_config {
            roder_config::save_search_index_enabled(params.enabled).map_err(internal_error)?;
        }
        let status = self.search_index_status(None);
        self.publish_search_index_status(status);
        Ok(serde_json::to_value(SettingsSetSearchIndexResult {
            search_index: SearchIndexSettings {
                enabled: params.enabled,
            },
        })
        .unwrap())
    }

    async fn handle_settings_set_shell(
        &self,
        params: SettingsSetShellParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let shell = roder_api::command_shell::normalize_command_shell(&params.shell)
            .ok_or_else(|| invalid_params("shell is required"))?;
        let cfg = self.runtime.set_command_shell(shell).await;
        if self.persist_user_config {
            roder_config::save_tools_shell(&cfg.command_shell).map_err(internal_error)?;
        }
        Ok(serde_json::to_value(SettingsSetShellResult {
            shell: shell_settings(&cfg.command_shell),
        })
        .unwrap())
    }

    async fn handle_settings_set_default_mode(
        &self,
        params: SettingsSetDefaultModeParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let cfg = self
            .runtime
            .set_policy_mode(params.mode, Some("settings default mode".to_string()))
            .await
            .map_err(internal_error)?;
        if self.persist_user_config {
            roder_config::save_default_policy_mode(policy_mode_config_value(cfg.policy_mode))
                .map_err(internal_error)?;
        }
        Ok(serde_json::to_value(SettingsSetDefaultModeResult {
            default_mode: cfg.policy_mode,
        })
        .unwrap())
    }

    async fn handle_settings_set_file_backed_dynamic_context(
        &self,
        params: SettingsSetFileBackedDynamicContextParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let cfg = self
            .runtime
            .set_file_backed_dynamic_context(params.enabled)
            .await;
        if self.persist_user_config {
            roder_config::save_file_backed_dynamic_context(cfg.file_backed_dynamic_context)
                .map_err(internal_error)?;
        }
        Ok(
            serde_json::to_value(SettingsSetFileBackedDynamicContextResult {
                enabled: cfg.file_backed_dynamic_context,
            })
            .unwrap(),
        )
    }
}

fn shell_settings(shell: &str) -> ShellSettings {
    ShellSettings {
        shell: shell.to_string(),
        options: roder_api::command_shell::command_shell_options(shell),
    }
}

fn web_search_mode_config_value(mode: HostedWebSearchMode) -> &'static str {
    match mode {
        HostedWebSearchMode::Disabled => "disabled",
        HostedWebSearchMode::Cached => "cached",
        HostedWebSearchMode::Live => "live",
    }
}

/// Build the full web-search settings snapshot from the hosted mode plus the
/// external provider router state persisted in user config. Lists only the
/// providers this build includes.
fn web_search_settings(mode: HostedWebSearchMode) -> WebSearchSettings {
    let snapshot = roder_config::web_search_router_snapshot();
    WebSearchSettings {
        mode,
        external_enabled: snapshot.external_enabled,
        external_provider: snapshot.external_provider,
        providers: snapshot
            .providers
            .into_iter()
            .filter(|entry| roder_extension_host::web_search_provider_built_in(&entry.id))
            .map(|entry| WebSearchProviderStatus {
                id: entry.id,
                enabled: entry.enabled,
                configured: entry.configured,
                active: entry.active,
            })
            .collect(),
    }
}

fn policy_mode_config_value(mode: roder_api::policy_mode::PolicyMode) -> &'static str {
    match mode {
        roder_api::policy_mode::PolicyMode::Default => "default",
        roder_api::policy_mode::PolicyMode::AcceptAll => "accept_edits",
        roder_api::policy_mode::PolicyMode::Bypass => "bypass",
    }
}
