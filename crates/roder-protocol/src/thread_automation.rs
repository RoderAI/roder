use roder_api::backend::{BackendAutomation, BackendAutomationUpdate};
use serde::{Deserialize, Serialize};

use crate::{ThreadId, TurnId};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TurnAbortRetryParams {
    pub thread_id: ThreadId,
    pub expected_turn_id: TurnId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnAbortRetryResult {
    pub turn_id: TurnId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadAutomationSettingsParams {
    pub thread_id: ThreadId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadSetAutomationSettingsParams {
    pub thread_id: ThreadId,
    pub settings: BackendAutomationUpdate,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadAutomationSettingsResult {
    pub thread_id: ThreadId,
    pub settings: BackendAutomation,
}

pub type ThreadSetAutomationSettingsResult = ThreadAutomationSettingsResult;
