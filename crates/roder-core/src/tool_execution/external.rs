use std::sync::Arc;

use roder_api::events::*;
use roder_api::tools::ToolResult;
use roder_api::transcript::{ToolResultRecord, tool_display_payload};
use serde_json::Value;
use time::OffsetDateTime;

use crate::runtime::Runtime;
use crate::tool_output::cap_tool_output_lines;

impl Runtime {
    /**
     * Publishes the call to the host client and pauses the turn on a oneshot until
     * `tools/resolve` answers, the configured timeout expires, or the turn is interrupted
     * (which cancels the pending entry). Timeout and cancellation surface as error tool
     * results so the turn continues instead of hanging.
     */
    pub(super) async fn execute_external_tool_call(
        self: &Arc<Self>,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        call: &roder_api::inference::ToolCallCompleted,
        parsed_args: Value,
    ) -> anyhow::Result<ToolResultRecord> {
        self.emit(RoderEvent::ToolCallStarted(ToolCallStarted {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            tool_id: call.id.clone(),
            tool_name: Some(call.name.clone()),
            display_payload: tool_display_payload(Some(&call.name), Some(&parsed_args), None),
            timestamp: OffsetDateTime::now_utc(),
        }))
        .await;
        let request_id = format!("exttool-{}", uuid::Uuid::new_v4());
        let (tx, rx) = tokio::sync::oneshot::channel();
        let mut pending = self.pending_external_tool_calls.lock().await;
        self.ensure_execution_authority()?;
        pending.insert(
            request_id.clone(),
            crate::runtime::PendingExternalToolCall {
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                tool_id: call.id.clone(),
                tool_name: call.name.clone(),
                tx,
            },
        );
        drop(pending);
        let delivered = self
            .emit_external_execution(RoderEvent::ExternalToolCallRequested(
                ExternalToolCallRequested {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    request_id: request_id.clone(),
                    tool_id: call.id.clone(),
                    tool_name: call.name.clone(),
                    arguments: parsed_args.clone(),
                    timestamp: OffsetDateTime::now_utc(),
                },
            ))
            .await;
        if let Err(error) = delivered {
            self.pending_external_tool_calls
                .lock()
                .await
                .remove(&request_id);
            return Err(error);
        }
        let timeout_seconds = self.status().await.external_tool_timeout_seconds;
        let timeout = std::time::Duration::from_secs(timeout_seconds);
        let mut rx = rx;
        let wait_result = tokio::time::timeout(timeout, &mut rx).await;
        let resolution = match wait_result {
            Ok(Ok(resolution)) => resolution,
            Ok(Err(_)) => crate::runtime::ExternalToolResolution {
                output: format!("external tool call {} was cancelled", call.name),
                is_error: true,
            },
            Err(_) => {
                let removed = self
                    .pending_external_tool_calls
                    .lock()
                    .await
                    .remove(&request_id);
                if removed.is_some() {
                    self.emit(RoderEvent::ExternalToolCallResolved(
                        ExternalToolCallResolved {
                            thread_id: thread_id.clone(),
                            turn_id: turn_id.clone(),
                            request_id: request_id.clone(),
                            tool_id: call.id.clone(),
                            tool_name: call.name.clone(),
                            outcome: ExternalToolCallOutcome::TimedOut,
                            is_error: true,
                            timestamp: OffsetDateTime::now_utc(),
                        },
                    ))
                    .await;
                    crate::runtime::ExternalToolResolution {
                        output: format!(
                            "external tool call {} timed out after {timeout_seconds}s waiting for tools/resolve",
                            call.name
                        ),
                        is_error: true,
                    }
                } else {
                    match rx.await {
                        Ok(resolution) => resolution,
                        Err(_) => crate::runtime::ExternalToolResolution {
                            output: format!("external tool call {} was cancelled", call.name),
                            is_error: true,
                        },
                    }
                }
            }
        };
        let item = ToolResultRecord {
            id: call.id.clone(),
            name: Some(call.name.clone()),
            result: cap_tool_output_lines(resolution.output),
            display_payload: tool_display_payload(Some(&call.name), Some(&parsed_args), None),
            is_error: resolution.is_error,
        };
        self.persist_and_emit_tool_result(thread_id, turn_id, &item, None)
            .await?;
        Ok(item)
    }

    pub(super) async fn resolve_user_input_request(
        &self,
        thread_id: &ThreadId,
        turn_id: &TurnId,
        result: ToolResult,
    ) -> anyhow::Result<ToolResult> {
        let Some(request) = result.data.get("user_input_request") else {
            return Ok(result);
        };
        let Some(request_id) = request.get("request_id").and_then(Value::as_str) else {
            return Ok(result);
        };
        let questions = request
            .get("questions")
            .cloned()
            .unwrap_or_else(|| serde_json::json!([]));
        if self.status().await.runtime_profile.is_non_interactive() {
            return Ok(ToolResult {
                id: result.id,
                name: result.name,
                text: "User input is unavailable in the current non-interactive runtime profile. Continue with reasonable defaults or fail with a clear blocker.".to_string(),
                data: serde_json::json!({
                    "request_id": request_id,
                    "questions": questions,
                    "unavailable": true,
                    "reason": "runtime_profile_non_interactive",
                }),
                is_error: true,
            });
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        let prompt = UserInputRequested {
            thread_id: thread_id.clone(),
            turn_id: turn_id.clone(),
            request_id: request_id.to_string(),
            questions,
            timestamp: OffsetDateTime::now_utc(),
        };
        self.pending_user_inputs.lock().await.insert(
            request_id.to_string(),
            crate::runtime::PendingUserInput {
                prompt: prompt.clone(),
                thread_id: thread_id.clone(),
                turn_id: turn_id.clone(),
                tx,
            },
        );
        self.emit(RoderEvent::UserInputRequested(prompt)).await;
        let answers = rx.await.unwrap_or_else(|_| serde_json::json!({}));
        Ok(ToolResult {
            id: result.id,
            name: result.name,
            text: format!("User input received:\n{}", answers),
            data: serde_json::json!({
                "request_id": request_id,
                "answers": answers,
            }),
            is_error: false,
        })
    }
}
