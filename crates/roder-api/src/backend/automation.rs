use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendAutomation {
    pub auto_compaction_enabled: bool,
    /// `None` if the runtime does not expose its current retry setting.
    pub auto_retry_enabled: Option<bool>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackendAutomationUpdate {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_compaction_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_retry_enabled: Option<bool>,
}
