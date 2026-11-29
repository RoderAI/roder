use serde::{Deserialize, Serialize};

/// A page of native session-tree metadata, in the backend's append order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendSessionEntries {
    pub entries: Vec<BackendSessionEntry>,
    pub leaf_id: Option<String>,
    pub next_cursor: Option<String>,
}

/// Parent links reconstruct the tree without exposing raw provider/tool data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendSessionEntry {
    pub id: String,
    pub parent_id: Option<String>,
    pub kind: String,
    pub timestamp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label_update: Option<BackendSessionLabelUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendSessionLabelUpdate {
    pub target_id: String,
    pub label: Option<String>,
}
