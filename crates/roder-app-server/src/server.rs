#[path = "settings_context_window.rs"]
mod settings_context_window;
#[path = "thread_mode.rs"]
mod thread_mode;

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use roder_api::events::EventReceiver;
use roder_api::inference_routing::ModelSelectionMode;
use roder_commands::CommandsRegistry;
use roder_core::Runtime;
use roder_protocol::*;
use roder_tasks::BackgroundRunner;
use tokio::sync::{OnceCell, RwLock, broadcast};

use crate::automations::AppServerFeatureConfig;
use crate::handlers;
use crate::protocol_contract::{protocol_thread_from_metadata, thread_status_for_activity};

mod provider_credentials;
mod service_tier;
mod thread_unload;

pub struct AppServer {
    pub runtime: Arc<Runtime>,
    pub(crate) system_instructions: Option<String>,
    pub(crate) runtime_lease_supervisor:
        std::sync::Mutex<Option<crate::hosted::lease_supervisor::HostedRuntimeLeaseSupervisor>>,
    pub(crate) runtime_owner_release: tokio::sync::Mutex<()>,
    pub(crate) external_tool_executors: Arc<crate::hosted::external_tools::ExecutorBindings>,
    pub(crate) agent_backend: Option<crate::backend::AgentBackendBridge>,
    pub(crate) workflows: crate::workflows::AppWorkflowService,
    pub(crate) tasks: BackgroundRunner,
    pub(crate) persist_user_config: bool,
    pub(crate) automatic_thread_titles: bool,
    pub(crate) features: AppServerFeatureConfig,
    pub(crate) automation_supervisor: Option<roder_automations::AutomationSupervisorHandle>,
    pub(crate) protocol_threads: RwLock<std::collections::HashMap<String, Thread>>,
    pub(crate) protocol_default_model: RwLock<Option<ProtocolThreadModelSelection>>,
    pub(crate) protocol_thread_models:
        RwLock<std::collections::HashMap<String, ProtocolThreadModelSelection>>,
    pub(crate) protocol_notifications: broadcast::Sender<JsonRpcNotification>,
    /// Aggregate outcomes for the app-server's combined runtime + background
    /// drain. Runtime-only metrics remain available through the same snapshot
    /// for restart and provider-cleanup accounting.
    pub(crate) lifecycle_shutdown_drains: AtomicUsize,
    pub(crate) lifecycle_clean_shutdowns: AtomicUsize,
    pub(crate) lifecycle_deadline_exceeded: AtomicUsize,
    pub(crate) lifecycle_persistence_failed: AtomicUsize,
    pub(crate) lifecycle_shutdown_duration_ms_total: AtomicUsize,
    pub(crate) workspaces: crate::workspaces::WorkspaceRegistry,
    pub(crate) workspace_files: crate::workspace_files::WorkspaceFileService,
    pub(crate) command_registry: OnceCell<CommandsRegistry>,
    /// Set once by `serve_agent_node` when this app-server is served as a
    /// remote agent node; `node/status` reports it.
    pub(crate) node_identity: std::sync::OnceLock<roder_protocol::agent_node::NodeIdentity>,
}

#[derive(Clone, Debug)]
pub(crate) struct ProtocolThreadModelSelection {
    pub provider: String,
    pub model: String,
    pub reasoning: Option<String>,
    pub selection_mode: ModelSelectionMode,
}

impl ProtocolThreadModelSelection {
    pub(crate) fn manual(provider: String, model: String, reasoning: Option<String>) -> Self {
        Self {
            selection_mode: ModelSelectionMode::manual(
                provider.clone(),
                model.clone(),
                reasoning.clone(),
            ),
            provider,
            model,
            reasoning,
        }
    }

    pub(crate) fn from_selection_mode(selection_mode: ModelSelectionMode) -> Self {
        let concrete = selection_mode.concrete_selection();
        Self {
            provider: concrete.provider,
            model: concrete.model,
            reasoning: selection_mode.reasoning().map(str::to_string),
            selection_mode,
        }
    }
}

impl AppServer {
    pub fn new(runtime: Arc<Runtime>) -> Self {
        Self::with_feature_config(runtime, AppServerFeatureConfig::default())
    }

    pub fn with_agent_backend(
        mut self,
        backend: Arc<dyn roder_api::backend::AgentBackend>,
    ) -> Self {
        self.agent_backend = Some(crate::backend::AgentBackendBridge::new(
            backend,
            self.runtime.clone(),
        ));
        self
    }

    /// Stop private terminal panes before the embedding process exits.
    pub async fn shutdown_terminal_backends(&self) -> anyhow::Result<()> {
        if let Some(backend) = &self.agent_backend {
            backend.shutdown_terminals().await?;
        }
        Ok(())
    }

    pub fn with_user_config_persistence(mut self) -> Self {
        self.persist_user_config = true;
        self
    }

    pub fn with_automatic_thread_titles(mut self) -> Self {
        self.automatic_thread_titles = true;
        self
    }

    pub(crate) fn persist_user_config_enabled(&self) -> bool {
        self.persist_user_config
    }

    pub async fn handle_request(&self, req: JsonRpcRequest) -> JsonRpcResponse {
        if let Some(backend) = &self.agent_backend
            && let Some(result) = backend.handle(&req).await
        {
            return json_rpc_response(req.id, result);
        }
        let result = handlers::default_router()
            .dispatch(self, req.method.as_str(), req.params)
            .await;
        json_rpc_response(req.id, result)
    }

    pub(crate) async fn live_thread_status(&self, thread_id: &str) -> ThreadStatus {
        let thread_id = thread_id.to_string();
        let activity = self.runtime.thread_activity(&thread_id).await;
        thread_status_for_activity(activity.active_turn_id, activity.active_flags)
    }

    pub(crate) async fn protocol_thread_from_metadata_with_live_status(
        &self,
        metadata: roder_api::thread::ThreadMetadata,
        turns: Option<Vec<Turn>>,
    ) -> Thread {
        let status = self.live_thread_status(&metadata.thread_id).await;
        protocol_thread_from_metadata(metadata, turns, status)
    }

    pub(crate) async fn thread_with_live_status(&self, mut thread: Thread) -> Thread {
        thread.status = self.live_thread_status(&thread.id).await;
        thread
    }

    pub(crate) async fn protocol_thread_model(
        &self,
        thread_id: &str,
    ) -> Option<ProtocolThreadModelSelection> {
        let metadata = self
            .runtime
            .load_thread_metadata(thread_id)
            .await
            .ok()
            .flatten();
        self.protocol_thread_model_from_metadata(thread_id, metadata.as_ref())
            .await
    }

    pub(crate) async fn protocol_thread_model_from_metadata(
        &self,
        thread_id: &str,
        metadata: Option<&roder_api::thread::ThreadMetadata>,
    ) -> Option<ProtocolThreadModelSelection> {
        if let Some(selection) = metadata.and_then(|metadata| {
            if let Some(selection_mode) = &metadata.selection_mode {
                return Some(ProtocolThreadModelSelection::from_selection_mode(
                    selection_mode.clone(),
                ));
            }
            match (&metadata.provider, &metadata.model) {
                (Some(provider), Some(model)) => Some(ProtocolThreadModelSelection::manual(
                    provider.clone(),
                    model.clone(),
                    None,
                )),
                _ => None,
            }
        }) {
            return Some(selection);
        }
        self.protocol_thread_models
            .read()
            .await
            .get(thread_id)
            .cloned()
    }

    pub fn subscribe_events(&self) -> EventReceiver {
        self.runtime.subscribe_events()
    }

    pub fn subscribe_notifications(&self) -> broadcast::Receiver<JsonRpcNotification> {
        self.protocol_notifications.subscribe()
    }

    pub(crate) fn publish_notification(&self, notification: JsonRpcNotification) {
        let _ = self.protocol_notifications.send(notification);
    }

    /// Marks this app-server as served by an agent node. Set once at node
    /// startup; later calls are ignored.
    pub fn set_node_identity(&self, identity: roder_protocol::agent_node::NodeIdentity) {
        let _ = self.node_identity.set(identity);
    }
}

fn json_rpc_response(
    id: Option<serde_json::Value>,
    result: Result<serde_json::Value, JsonRpcError>,
) -> JsonRpcResponse {
    match result {
        Ok(val) => JsonRpcResponse {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(val),
            error: None,
        },
        Err(err) => JsonRpcResponse {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(err),
        },
    }
}

pub(crate) fn invalid_params(err: impl std::fmt::Display) -> JsonRpcError {
    JsonRpcError {
        code: -32602,
        message: format!("Invalid params: {err}"),
        data: None,
    }
}

pub(crate) fn internal_error(err: impl std::fmt::Display) -> JsonRpcError {
    let details = format!("{err:#}");
    JsonRpcError {
        code: -32000,
        message: details.clone(),
        data: Some(serde_json::json!({ "details": details })),
    }
}

pub(crate) fn not_found(message: impl Into<String>) -> JsonRpcError {
    JsonRpcError {
        code: -32602,
        message: message.into(),
        data: None,
    }
}

pub(crate) fn invalid_params_error(err: impl std::fmt::Display) -> JsonRpcError {
    let details = format!("{err:#}");
    JsonRpcError {
        code: -32602,
        message: details.clone(),
        data: Some(serde_json::json!({ "details": details })),
    }
}
