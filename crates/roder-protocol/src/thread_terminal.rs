pub use roder_api::backend::{
    BackendTerminalCommand, BackendTerminalCursor, BackendTerminalFrame, BackendTerminalInput,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadTerminalReadParams {
    pub thread_id: String,
}

pub type ThreadTerminalReadResult = BackendTerminalFrame;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadTerminalInputParams {
    pub thread_id: String,
    pub input: BackendTerminalInput,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadTerminalResizeParams {
    pub thread_id: String,
    pub columns: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadTerminalAck {
    pub ok: bool,
}

pub type ThreadTerminalInputResult = ThreadTerminalAck;
pub type ThreadTerminalResizeResult = ThreadTerminalAck;
