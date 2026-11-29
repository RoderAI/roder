use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackendQueueMode {
    All,
    OneAtATime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendQueueModes {
    pub steering_mode: BackendQueueMode,
    pub follow_up_mode: BackendQueueMode,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackendQueueModesUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steering_mode: Option<BackendQueueMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_up_mode: Option<BackendQueueMode>,
}

/// Text removed from the backend's queues, in delivery order within each
/// queue. The backend does not return queued attachments.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendQueuedText {
    pub steering: Vec<String>,
    pub follow_up: Vec<String>,
}

impl BackendQueuedText {
    pub fn is_empty(&self) -> bool {
        self.steering.is_empty() && self.follow_up.is_empty()
    }
}

/// Counts only: queued input has not become transcript content yet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendQueueCounts {
    pub steering: usize,
    pub follow_up: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendQueueUpdate {
    pub thread_id: String,
    pub turn_id: String,
    pub pending: BackendQueueCounts,
}
