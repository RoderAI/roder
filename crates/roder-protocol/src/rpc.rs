use roder_api::events::TurnId;
use roder_api::lifecycle::LifecycleMetricsSnapshot;
use roder_api::model_ref::default_roder_backend;
use roder_api::processes::ProcessId;
use roder_api::tasks::TaskId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    #[serde(default = "default_jsonrpc_version")]
    pub jsonrpc: String,
    pub id: Option<serde_json::Value>,
    pub method: String,
    pub params: Option<serde_json::Value>,
}

fn default_jsonrpc_version() -> String {
    "2.0".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcNotification {
    #[serde(default = "default_jsonrpc_version")]
    pub jsonrpc: String,
    pub method: String,
    pub params: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResult {
    #[serde(default = "default_roder_backend")]
    pub backend: String,
    pub provider: String,
    pub model: String,
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend_capabilities: Option<AgentBackendCapabilities>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentBackendCapabilities {
    pub terminal: bool,
}

/// Requests a bounded runtime shutdown drain. It is intentionally distinct
/// from `turn/interrupt`: it rejects new turns, interrupts all locally owned
/// active turns, and waits for their runtime cleanup paths before reporting.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeDrainParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeDrainStatus {
    Clean,
    DeadlineExceeded,
    PersistenceFailed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeDrainResult {
    pub status: RuntimeDrainStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interrupted_turn_ids: Vec<TurnId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remaining_turn_ids: Vec<TurnId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quiesced_task_ids: Vec<TaskId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cancelled_task_ids: Vec<TaskId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stopped_process_ids: Vec<ProcessId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remaining_process_ids: Vec<ProcessId>,
}

/// Read-only process-local lifecycle metrics. The fixed counter fields are
/// deliberately redacted and never contain provider, command, process, thread,
/// or turn identifiers.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LifecycleMetricsParams {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LifecycleMetricsResult {
    pub metrics: LifecycleMetricsSnapshot,
}
