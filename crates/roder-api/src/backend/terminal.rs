use serde::{Deserialize, Serialize};

/// A complete screen in terminal cell coordinates. Lines contain printable UTF-8.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendTerminalFrame {
    pub columns: u16,
    pub rows: u16,
    pub lines: Vec<String>,
    pub cursor: Option<BackendTerminalCursor>,
    pub closed: bool,
    pub ready_for_turn: bool,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendTerminalCursor {
    pub column: u16,
    pub row: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum BackendTerminalInput {
    Text {
        text: String,
    },
    Paste {
        text: String,
    },
    Key {
        key: String,
    },
    Command {
        command: BackendTerminalCommand,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        arguments: String,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BackendTerminalCommand {
    Workflows,
    Tasks,
}

impl BackendTerminalCommand {
    pub fn slash_command(self) -> &'static str {
        match self {
            Self::Workflows => "/workflows",
            Self::Tasks => "/tasks",
        }
    }
}
