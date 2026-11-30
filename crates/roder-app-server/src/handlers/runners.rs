use roder_protocol::*;

use crate::router::RpcRouter;
use crate::server::{AppServer, invalid_params_error};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .no_params("runners/list", |s| Box::pin(s.handle_runners_list()))
        .typed("runners/select", |s, p| {
            Box::pin(s.handle_runners_select(p))
        })
        .no_params("runners/session", |s| Box::pin(s.handle_runners_session()))
        .no_params("runners/snapshot", |s| {
            Box::pin(s.handle_runners_snapshot())
        })
        .no_params("runners/delete", |s| Box::pin(s.handle_runners_delete()))
        .no_params("runners/ports", |s| Box::pin(s.handle_runners_ports()))
        .typed("runners/pause", |s, p| {
            Box::pin(s.handle_runners_lifecycle("pause", p))
        })
        .typed("runners/resume", |s, p| {
            Box::pin(s.handle_runners_lifecycle("resume", p))
        })
        .typed("runners/detach", |s, p| {
            Box::pin(s.handle_runners_lifecycle("detach", p))
        })
        .typed("runners/rejoin", |s, p| {
            Box::pin(s.handle_runners_lifecycle("rejoin", p))
        });
}

impl AppServer {
    async fn handle_runners_list(&self) -> Result<serde_json::Value, JsonRpcError> {
        let cfg = self.runtime.status().await;
        let providers = self
            .runtime
            .registry()
            .remote_runner_providers
            .iter()
            .map(|provider| RunnerProviderDescriptor {
                provider_id: provider.id(),
                capabilities: provider.capabilities(),
                setup_hint: provider.setup_hint(),
            })
            .collect::<Vec<_>>();
        Ok(serde_json::to_value(RunnersListResult {
            active: runner_status(cfg.remote_runner_destination.as_ref(), None),
            providers,
        })
        .unwrap())
    }

    async fn handle_runners_select(
        &self,
        params: RunnersSelectParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let provider_id = params
            .provider_id
            .unwrap_or_else(|| params.destination_id.clone());
        let Some(provider) = self
            .runtime
            .registry()
            .remote_runner_providers
            .iter()
            .find(|provider| provider.id() == provider_id)
        else {
            return Err(JsonRpcError {
                code: -32602,
                message: format!("unknown runner provider {provider_id:?}"),
                data: None,
            });
        };
        let destination = roder_api::remote_runner::RunnerDestination {
            id: params.destination_id,
            provider_id,
            config: params.config,
            default_manifest: params.manifest,
        };
        provider
            .validate_destination(&destination)
            .await
            .map_err(invalid_params_error)?;
        self.runtime
            .set_remote_runner_destination(Some(destination.clone()))
            .await;
        Ok(serde_json::to_value(RunnersSelectResult {
            active: runner_status(Some(&destination), None),
        })
        .unwrap())
    }

    async fn handle_runners_session(&self) -> Result<serde_json::Value, JsonRpcError> {
        let cfg = self.runtime.status().await;
        Ok(serde_json::to_value(RunnersSessionResult {
            active: runner_status(cfg.remote_runner_destination.as_ref(), None),
        })
        .unwrap())
    }

    async fn handle_runners_snapshot(&self) -> Result<serde_json::Value, JsonRpcError> {
        Ok(serde_json::to_value(RunnersSnapshotResult { snapshot: None }).unwrap())
    }

    async fn handle_runners_delete(&self) -> Result<serde_json::Value, JsonRpcError> {
        self.runtime.set_remote_runner_destination(None).await;
        Ok(serde_json::to_value(RunnersDeleteResult { deleted: true }).unwrap())
    }

    async fn handle_runners_ports(&self) -> Result<serde_json::Value, JsonRpcError> {
        Ok(serde_json::to_value(RunnersPortsResult { ports: Vec::new() }).unwrap())
    }

    async fn handle_runners_lifecycle(
        &self,
        action: &str,
        params: RunnersLifecycleParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let thread_id = params.thread_id;
        // Note: `if/else` (not a string-literal `match`) keeps the dispatch
        // method-manifest scanner from mistaking these lifecycle actions for
        // top-level JSON-RPC method handlers in `handle_request`.
        let state = if action == "pause" {
            self.runtime.pause_thread_runner(&thread_id).await
        } else if action == "resume" {
            self.runtime.resume_thread_runner(&thread_id).await
        } else if action == "detach" {
            self.runtime.detach_thread_runner(&thread_id).await
        } else if action == "rejoin" {
            self.runtime
                .rejoin_thread_runner(&thread_id, params.sandbox)
                .await
        } else {
            return Err(invalid_params_error(format!(
                "unknown runner lifecycle action {action:?}"
            )));
        }
        .map_err(invalid_params_error)?;
        let paused = state
            .metadata
            .get("paused")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        Ok(serde_json::to_value(RunnersLifecycleResult {
            action: action.to_string(),
            provider_id: state.provider_id,
            session_id: Some(state.session_id),
            paused,
            detached: action == "detach",
        })
        .unwrap())
    }
}

pub(crate) fn runner_status(
    destination: Option<&roder_api::remote_runner::RunnerDestination>,
    session_id: Option<String>,
) -> Option<RunnerStatus> {
    destination.map(|destination| RunnerStatus {
        destination_id: destination.id.clone(),
        provider_id: destination.provider_id.clone(),
        state: if session_id.is_some() {
            "active".to_string()
        } else {
            "configured".to_string()
        },
        session_id,
    })
}
