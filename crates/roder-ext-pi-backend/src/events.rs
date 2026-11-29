use std::collections::{HashMap, VecDeque};

use roder_api::backend::{BackendCompaction, BackendEvent};
use roder_api::inference::TokenUsage;
use roder_api::reliability::ReliabilityDetails;
use roder_api::transcript::{InputImage, UserMessage};
use serde_json::Value;

pub(crate) struct Turn {
    pub(crate) id: String,
    pub(crate) provider_retry: bool,
    tool_output: HashMap<String, String>,
    usage: Option<TokenUsage>,
    final_error: Option<String>,
    saw_initial_user_message: bool,
}

impl Turn {
    pub(crate) fn new(id: String) -> Self {
        Self {
            id,
            provider_retry: false,
            tool_output: HashMap::new(),
            usage: None,
            final_error: None,
            saw_initial_user_message: false,
        }
    }

    /// Returns true when Pi has finished all work for the prompt.
    pub(crate) fn ingest(&mut self, record: &Value, events: &mut VecDeque<BackendEvent>) -> bool {
        match record["type"].as_str().unwrap_or_default() {
            "message_start" if record["message"]["role"] == "user" => {
                // The bridge already recorded the first submitted prompt.
                if self.saw_initial_user_message {
                    events.push_back(BackendEvent::QueuedInputDelivered(user_message(
                        &record["message"]["content"],
                    )));
                }
                self.saw_initial_user_message = true;
            }
            "message_update" => {
                let update = &record["assistantMessageEvent"];
                if let Some(delta) = update["delta"].as_str().filter(|delta| !delta.is_empty()) {
                    match update["type"].as_str() {
                        Some("text_delta") => events.push_back(BackendEvent::Text(delta.into())),
                        Some("thinking_delta") => {
                            events.push_back(BackendEvent::Reasoning(delta.into()));
                        }
                        _ => {}
                    }
                }
            }
            "compaction_start" if record["reason"] != "manual" => {
                events.push_back(BackendEvent::CompactionStarted);
            }
            "compaction_end" if record["reason"] != "manual" => {
                let result = &record["result"];
                self.add_usage(tokens(&result["usage"]));
                let outcome = if result.is_object() {
                    compacted(result)
                } else {
                    let fallback = if record["aborted"] == true {
                        "cancelled"
                    } else {
                        "Pi did not compact the context"
                    };
                    BackendCompaction {
                        reason: Some(record["errorMessage"].as_str().unwrap_or(fallback).into()),
                        ..Default::default()
                    }
                };
                events.push_back(BackendEvent::CompactionFinished(outcome));
            }
            "auto_retry_start" | "summarization_retry_scheduled" => {
                if record["type"] == "auto_retry_start" {
                    self.provider_retry = true;
                }
                let attempt = record["attempt"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok());
                let max_attempts = record["maxAttempts"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok());
                if let (Some(attempt), Some(max_attempts)) = (attempt, max_attempts) {
                    let operation = if record["type"] == "auto_retry_start" {
                        "Pi provider retry"
                    } else {
                        "Pi summarization retry"
                    };
                    let message = record["errorMessage"].as_str().unwrap_or("transient error");
                    events.push_back(BackendEvent::RetryScheduled {
                        attempt,
                        max_attempts,
                        delay_ms: record["delayMs"].as_u64(),
                        details: ReliabilityDetails::redacted(format!("{operation}: {message}")),
                    });
                }
            }
            "auto_retry_end" => {
                self.provider_retry = false;
                if record["success"] == false
                    && let Some(error) = record["finalError"]
                        .as_str()
                        .filter(|error| !error.is_empty())
                {
                    self.final_error = Some(error.into());
                }
            }
            "message_end" => {
                let message = &record["message"];
                if message["role"] == "assistant" {
                    self.add_usage(tokens(&message["usage"]));
                    self.final_error = (message["stopReason"] == "error").then(|| {
                        message["errorMessage"]
                            .as_str()
                            .unwrap_or("Pi reported a model error")
                            .into()
                    });
                }
            }
            "tool_execution_start" => {
                if let Some(id) = record["toolCallId"].as_str() {
                    events.push_back(BackendEvent::ToolStarted {
                        id: id.into(),
                        label: tool_name(record).into(),
                        input: record.get("args").cloned(),
                    });
                }
            }
            "tool_execution_update" => {
                if let Some(id) = record["toolCallId"].as_str() {
                    let previous = self.tool_output.entry(id.into()).or_default();
                    let text = result_text(&record["partialResult"]);
                    emit_output_delta(events, id, &text, previous);
                    *previous = text;
                }
            }
            "tool_execution_end" => {
                if let Some(id) = record["toolCallId"].as_str() {
                    let text = result_text(&record["result"]);
                    let previous = self.tool_output.remove(id).unwrap_or_default();
                    emit_output_delta(events, id, &text, &previous);
                    let is_error = record["isError"].as_bool().unwrap_or(false);
                    events.push_back(BackendEvent::ToolFinished {
                        id: id.into(),
                        label: tool_name(record).into(),
                        summary: if is_error {
                            "Tool failed"
                        } else {
                            "Tool completed"
                        }
                        .into(),
                        is_error,
                    });
                }
            }
            "agent_settled" => {
                if let Some(usage) = self.usage.take() {
                    events.push_back(BackendEvent::Usage(usage));
                }
                let status = if record["aborted"] == true {
                    "interrupted".into()
                } else if let Some(error) = self.final_error.take() {
                    ReliabilityDetails::redacted(format!("Pi turn failed: {error}")).message
                } else {
                    "completed".into()
                };
                events.push_back(BackendEvent::TurnFinished {
                    turn_id: self.id.clone(),
                    status,
                });
                return true;
            }
            _ => {}
        }
        false
    }

    fn add_usage(&mut self, usage: Option<TokenUsage>) {
        if let Some(usage) = usage {
            if let Some(total) = self.usage.as_mut() {
                total.add_assign(&usage);
            } else {
                self.usage = Some(usage);
            }
        }
    }
}

pub(crate) fn compacted(result: &Value) -> BackendCompaction {
    let count = |key: &str| {
        result[key]
            .as_u64()
            .unwrap_or_default()
            .min(u32::MAX.into()) as u32
    };
    BackendCompaction {
        compacted: true,
        estimated_tokens_before: count("tokensBefore"),
        estimated_tokens_after: count("estimatedTokensAfter"),
        ..Default::default()
    }
}

fn tool_name(record: &Value) -> &str {
    record["toolName"].as_str().unwrap_or("Pi tool")
}

fn result_text(result: &Value) -> String {
    content_text(&result["content"])
}

pub(crate) fn content_text(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.into();
    }
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn user_message(content: &Value) -> UserMessage {
    let images = content
        .as_array()
        .into_iter()
        .flatten()
        .filter(|block| block["type"] == "image")
        .filter_map(|block| {
            let mime = block["mimeType"].as_str()?;
            let data = block["data"].as_str()?;
            mime.starts_with("image/").then(|| InputImage {
                image_url: format!("data:{mime};base64,{data}"),
            })
        })
        .collect();
    UserMessage::with_images(content_text(content), images)
}

fn emit_output_delta(events: &mut VecDeque<BackendEvent>, id: &str, text: &str, previous: &str) {
    let delta = text.strip_prefix(previous).unwrap_or(text);
    if !delta.is_empty() {
        events.push_back(BackendEvent::ToolOutput {
            id: id.into(),
            text: delta.into(),
        });
    }
}

pub(crate) fn tokens(usage: &Value) -> Option<TokenUsage> {
    let count = |key: &str| usage[key].as_u64().unwrap_or(0).min(u32::MAX.into()) as u32;
    let total = usage["totalTokens"].as_u64()?.min(u32::MAX.into()) as u32;
    let cached = count("cacheRead");
    let cache_write = count("cacheWrite");
    let input = count("input")
        .saturating_add(cached)
        .saturating_add(cache_write);
    let mut mapped = TokenUsage::new(input, count("output"), total);
    mapped.cached_prompt_tokens = cached;
    mapped.cache_creation_prompt_tokens = cache_write;
    mapped.context_tokens = Some(total);
    Some(mapped)
}
