use roder_api::backend::BackendSessionEntries;
use serde::{Deserialize, Serialize};

use crate::ThreadId;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadSessionEntriesParams {
    pub thread_id: ThreadId,
    pub cursor: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSessionEntriesResult {
    pub thread_id: ThreadId,
    #[serde(flatten)]
    pub page: BackendSessionEntries,
}
