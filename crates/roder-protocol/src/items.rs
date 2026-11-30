use roder_api::events::{ThreadId, TurnId};
use roder_api::transcript::InputImage;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::providers::InferenceRoutingDecisionEvent;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ThreadItemStatus {
    InProgress,
    Completed,
    Failed,
}

impl From<roder_api::thread::ThreadItemStatus> for ThreadItemStatus {
    fn from(value: roder_api::thread::ThreadItemStatus) -> Self {
        match value {
            roder_api::thread::ThreadItemStatus::InProgress => Self::InProgress,
            roder_api::thread::ThreadItemStatus::Completed => Self::Completed,
            roder_api::thread::ThreadItemStatus::Failed => Self::Failed,
        }
    }
}

// reason: serde wire type; boxing variants would change the public shape
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Item {
    UserMessage {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<InputImage>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<ThreadItemStatus>,
    },
    AgentMessage {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<ThreadItemStatus>,
    },
    Reasoning {
        id: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        summary: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        content: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<ThreadItemStatus>,
    },
    ToolExecution {
        id: String,
        #[serde(rename = "toolCallId")]
        tool_call_id: String,
        #[serde(rename = "toolName")]
        tool_name: String,
        status: ThreadItemStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<serde_json::Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    RoutingDecision {
        id: String,
        decision: InferenceRoutingDecisionEvent,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<ThreadItemStatus>,
    },
    Compaction {
        id: String,
        summary: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<ThreadItemStatus>,
    },
    Error {
        id: String,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<ThreadItemStatus>,
    },
    Raw {
        id: String,
        payload: serde_json::Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<ThreadItemStatus>,
    },
}

impl From<roder_api::thread::ThreadItem> for Item {
    fn from(value: roder_api::thread::ThreadItem) -> Self {
        match value {
            roder_api::thread::ThreadItem::UserMessage {
                id,
                text,
                images,
                status,
            } => Self::UserMessage {
                id,
                text,
                images,
                status: status.map(Into::into),
            },
            roder_api::thread::ThreadItem::AgentMessage {
                id,
                text,
                phase,
                status,
            } => Self::AgentMessage {
                id,
                text,
                phase,
                status: status.map(Into::into),
            },
            roder_api::thread::ThreadItem::Reasoning {
                id,
                summary,
                content,
                status,
            } => Self::Reasoning {
                id,
                summary,
                content,
                status: status.map(Into::into),
            },
            roder_api::thread::ThreadItem::ToolExecution {
                id,
                tool_call_id,
                tool_name,
                status,
                input,
                output,
                error,
            } => Self::ToolExecution {
                id,
                tool_call_id,
                tool_name,
                status: status.into(),
                input,
                output,
                error,
            },
            roder_api::thread::ThreadItem::RoutingDecision {
                id,
                decision,
                status,
            } => Self::RoutingDecision {
                id,
                decision: decision.into(),
                status: status.map(Into::into),
            },
            roder_api::thread::ThreadItem::Compaction {
                id,
                summary,
                status,
            } => Self::Compaction {
                id,
                summary,
                status: status.map(Into::into),
            },
            roder_api::thread::ThreadItem::Error {
                id,
                message,
                status,
            } => Self::Error {
                id,
                message,
                status: status.map(Into::into),
            },
            roder_api::thread::ThreadItem::Raw {
                id,
                payload,
                status,
            } => Self::Raw {
                id,
                payload,
                status: status.map(Into::into),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ThreadItemDelta {
    AgentMessageText {
        delta: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase: Option<String>,
    },
    ReasoningText {
        delta: String,
        #[serde(rename = "contentIndex")]
        content_index: usize,
    },
    ReasoningSummaryPartAdded {
        #[serde(rename = "summaryIndex")]
        summary_index: usize,
    },
    ReasoningSummaryText {
        delta: String,
        #[serde(rename = "summaryIndex")]
        summary_index: usize,
    },
}

impl From<roder_api::thread::ThreadItemDelta> for ThreadItemDelta {
    fn from(value: roder_api::thread::ThreadItemDelta) -> Self {
        match value {
            roder_api::thread::ThreadItemDelta::AgentMessageText { delta, phase } => {
                Self::AgentMessageText { delta, phase }
            }
            roder_api::thread::ThreadItemDelta::ReasoningText {
                delta,
                content_index,
            } => Self::ReasoningText {
                delta,
                content_index,
            },
            roder_api::thread::ThreadItemDelta::ReasoningSummaryPartAdded { summary_index } => {
                Self::ReasoningSummaryPartAdded { summary_index }
            }
            roder_api::thread::ThreadItemDelta::ReasoningSummaryText {
                delta,
                summary_index,
            } => Self::ReasoningSummaryText {
                delta,
                summary_index,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ThreadItemEventKind {
    ItemStarted {
        item: Item,
    },
    ItemDelta {
        #[serde(rename = "itemId")]
        item_id: String,
        delta: ThreadItemDelta,
    },
    ItemCompleted {
        item: Item,
    },
}

impl From<roder_api::thread::ThreadItemEventKind> for ThreadItemEventKind {
    fn from(value: roder_api::thread::ThreadItemEventKind) -> Self {
        match value {
            roder_api::thread::ThreadItemEventKind::ItemStarted { item } => {
                Self::ItemStarted { item: item.into() }
            }
            roder_api::thread::ThreadItemEventKind::ItemDelta { item_id, delta } => {
                Self::ItemDelta {
                    item_id,
                    delta: delta.into(),
                }
            }
            roder_api::thread::ThreadItemEventKind::ItemCompleted { item } => {
                Self::ItemCompleted { item: item.into() }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThreadItemEvent {
    pub seq: u64,
    pub event_id: String,
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
    pub event: ThreadItemEventKind,
}

impl From<roder_api::thread::ThreadItemEvent> for ThreadItemEvent {
    fn from(value: roder_api::thread::ThreadItemEvent) -> Self {
        Self {
            seq: value.seq,
            event_id: value.event_id,
            thread_id: value.thread_id,
            turn_id: value.turn_id,
            timestamp: value.timestamp,
            event: value.event.into(),
        }
    }
}
