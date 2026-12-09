use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::context::ContextBlockKind;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InputImage {
    pub image_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UserMessage {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<InputImage>,
    /// Set when the runtime injected this message as per-turn context (an
    /// entry-point hint, skill body, memory, ...) rather than the user typing
    /// it. The model sees it as a user message on every later turn, so the
    /// request prefix stays byte-identical; history views hide it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_block: Option<ContextBlockOrigin>,
}

/// Provenance of a runtime-injected per-turn context message.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContextBlockOrigin {
    pub id: String,
    pub kind: ContextBlockKind,
}

impl UserMessage {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            images: Vec::new(),
            context_block: None,
        }
    }

    pub fn with_images(text: impl Into<String>, images: Vec<InputImage>) -> Self {
        Self {
            text: text.into(),
            images,
            context_block: None,
        }
    }

    pub fn context_block(
        text: impl Into<String>,
        id: impl Into<String>,
        kind: ContextBlockKind,
    ) -> Self {
        Self {
            text: text.into(),
            images: Vec::new(),
            context_block: Some(ContextBlockOrigin {
                id: id.into(),
                kind,
            }),
        }
    }

    pub fn is_context_block(&self) -> bool {
        self.context_block.is_some()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AssistantMessage {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ReasoningSummary {
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCallRecord {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolResultRecord {
    pub id: String,
    pub name: Option<String>,
    pub result: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_payload: Option<serde_json::Value>,
    pub is_error: bool,
}

/// Reserved `display_payload` key carrying an image content block produced by
/// `view_image` and desktop observation tools. Providers forward the inline
/// image to the model and ACP clients receive an image content block. Kept out
/// of the scalar allow-list because it is a large data URL, not a display field.
pub const VIEW_IMAGE_DISPLAY_KEY: &str = "__view_image";

/// A bounded inline image carried by a tool result. Never fetch external URLs
/// while replaying a tool result or forwarding it to an ACP client.
pub fn tool_result_image(payload: Option<&Value>) -> Option<(&str, &str)> {
    use base64::Engine;
    let url = payload?
        .get(VIEW_IMAGE_DISPLAY_KEY)?
        .get("image_url")?
        .as_str()?;
    let (mime, data) = url.strip_prefix("data:")?.split_once(";base64,")?;
    if !matches!(
        mime,
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    ) || data.is_empty()
        || data.len() > 12 * 1024 * 1024
    {
        return None;
    }
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    Some((mime, data))
}

/// Reserved `display_payload` key carrying the short notes a native computer
/// call returns beside its screenshot (a new tab, a dialog, an HTTP error, a
/// batch that stopped early). The executor also writes them into its result
/// text for engines that read text; a provider that replays them apart from the
/// screenshot reads them from here, so no provider parses the text layout.
/// Only the result data is read for this key, never the call's arguments. Not a
/// scalar, so it has its own bounded entry in [`tool_display_payload`].
pub const COMPUTER_NOTES_DISPLAY_KEY: &str = "computer_notes";
/// Notes a display payload keeps, at most.
pub const MAX_COMPUTER_NOTES: usize = 8;
/// Characters in one kept note, at most (a longer note is cut and ends in `…`).
pub const COMPUTER_NOTE_CHARS: usize = 160;

pub fn tool_display_payload(
    tool_name: Option<&str>,
    arguments: Option<&Value>,
    data: Option<&Value>,
) -> Option<Value> {
    let mut payload = Map::new();
    merge_display_fields(&mut payload, arguments);
    if tool_name.is_some_and(|name| name.starts_with("cua_"))
        && let Some(Value::Object(arguments)) = arguments
        && serde_json::to_vec(arguments).is_ok_and(|bytes| bytes.len() <= 32 * 1024)
    {
        payload.extend(arguments.clone());
    }
    merge_display_fields(&mut payload, data);
    if let Some(Value::Object(source)) = data {
        if let Some(image) = source.get(VIEW_IMAGE_DISPLAY_KEY) {
            payload.insert(VIEW_IMAGE_DISPLAY_KEY.to_string(), image.clone());
        }
        let notes = bounded_computer_notes(source.get(COMPUTER_NOTES_DISPLAY_KEY));
        if !notes.is_empty() {
            payload.insert(COMPUTER_NOTES_DISPLAY_KEY.to_string(), Value::from(notes));
        }
    }
    (!payload.is_empty()).then_some(Value::Object(payload))
}

/// The notes a record carries for a native computer result, at most
/// [`MAX_COMPUTER_NOTES`] of at most [`COMPUTER_NOTE_CHARS`] characters, in
/// order. Bounded again here whatever wrote the record, so a reader of a stored
/// payload is not trusting the writer's limits. The words come from the page:
/// the reader labels them untrusted before a model sees them.
pub fn tool_result_computer_notes(payload: Option<&Value>) -> Vec<String> {
    bounded_computer_notes(payload.and_then(|payload| payload.get(COMPUTER_NOTES_DISPLAY_KEY)))
}

/// The string items of an array that are not blank, cut to the note limits.
/// Anything else (a non-array, a number, a nested value) is not a note.
fn bounded_computer_notes(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|note| !note.trim().is_empty())
        .take(MAX_COMPUTER_NOTES)
        .map(|note| match note.chars().count() > COMPUTER_NOTE_CHARS {
            true => {
                let kept: String = note.chars().take(COMPUTER_NOTE_CHARS - 1).collect();
                format!("{kept}…")
            }
            false => note.to_string(),
        })
        .collect()
}

fn merge_display_fields(payload: &mut Map<String, Value>, source: Option<&Value>) {
    let Some(Value::Object(source)) = source else {
        return;
    };
    for key in [
        "path",
        "dir",
        "directory",
        "file",
        "action",
        "query",
        "url",
        "pattern",
        "regex",
        "glob",
        "command",
        "cmd",
        "shell_command",
        "name",
        "displayName",
        "skill",
        "shown",
        "total_lines",
        "next_offset",
        "truncated",
        "engine",
        "candidate_files",
        "verified_files",
        "elapsed_ms",
        "index_bytes",
        "index_build_time_ms",
    ] {
        let Some(value) = source.get(key).and_then(display_value) else {
            continue;
        };
        payload.insert(key.to_string(), value);
    }
}

fn display_value(value: &Value) -> Option<Value> {
    match value {
        Value::String(text) if !text.is_empty() && text.len() <= 500 => Some(value.clone()),
        Value::Number(_) | Value::Bool(_) => Some(value.clone()),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FileChangeRecord {
    pub path: String,
    pub change_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ContextCompactionRecord {
    pub summary: String,
    /// The items the window kept verbatim after this summary when it was
    /// written, in request order. They were persisted before the summary (or
    /// only ever existed in the window, like pruned tool outputs), so history
    /// replay reads them from here: `[summary] + retained_window + [items
    /// persisted after the summary]`. Empty on a record inside a live window,
    /// where the items follow the record directly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retained_window: Vec<TranscriptItem>,
}

impl ContextCompactionRecord {
    /// A summary record without a stored window.
    pub fn new(summary: impl Into<String>) -> Self {
        Self {
            summary: summary.into(),
            retained_window: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ErrorRecord {
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum TranscriptItem {
    UserMessage(UserMessage),
    AssistantMessage(AssistantMessage),
    ReasoningSummary(ReasoningSummary),
    ToolCall(ToolCallRecord),
    ToolResult(ToolResultRecord),
    FileChange(FileChangeRecord),
    ContextCompaction(ContextCompactionRecord),
    Error(ErrorRecord),
    ProviderMetadata(serde_json::Value),
}

impl TranscriptItem {
    /// A user-role message the runtime injected as per-turn context; see
    /// [`UserMessage::context_block`].
    pub fn is_context_block(&self) -> bool {
        matches!(self, Self::UserMessage(message) if message.is_context_block())
    }
}

#[cfg(test)]
mod tests;
