use roder_api::backend::{BackendQueueModes, BackendQueueModesUpdate, BackendQueuedText};
use serde::{Deserialize, Serialize};

use crate::{ThreadId, TurnId};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TurnClearQueueParams {
    pub thread_id: ThreadId,
    pub expected_turn_id: TurnId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnClearQueueResult {
    pub turn_id: TurnId,
    pub cleared_queue: BackendQueuedText,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadQueueModesParams {
    pub thread_id: ThreadId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadSetQueueModesParams {
    pub thread_id: ThreadId,
    pub modes: BackendQueueModesUpdate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadQueueModesResult {
    pub thread_id: ThreadId,
    pub modes: BackendQueueModes,
}

pub type ThreadSetQueueModesResult = ThreadQueueModesResult;
