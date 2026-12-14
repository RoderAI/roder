use roder_app_client::AppClient;
use roder_protocol::{JsonRpcRequest, ThreadCompactParams, ThreadCompactResult};

use super::{AgentBackendChoice, TuiApp, decode_response, slash_command_suffix};

pub(super) fn skipped(reason: &str) -> String {
    let reason = match reason {
        "turn_active" => "wait for the current turn to finish",
        "empty_transcript" => "the conversation is empty",
        "new_input" => "new input arrived",
        "prune_sufficient" => "trimming tool output was enough",
        "below_threshold" | "hysteresis" => "there is enough context space",
        "already_compacted_this_turn" => "already compacted this turn",
        other => other,
    };
    format!("Context compaction skipped: {reason}")
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(super) async fn run_compact_slash_command(&mut self, args: &str) {
        let turn_id = self
            .active_turn_id
            .clone()
            .unwrap_or_else(|| "slash-compact".to_string());
        let preserve_hint = args.trim();
        let preserve_hint = (!preserve_hint.is_empty()).then(|| preserve_hint.to_string());
        match thread_compact(
            &self.client,
            ThreadCompactParams {
                thread_id: self.thread_id.clone(),
                turn_id,
                preserve_hint,
            },
        )
        .await
        {
            // The Roder server also delivers the start and measured result
            // on the event stream. Other backends may only send the RPC reply.
            Ok(result) if result.compacted && self.agent_backend == AgentBackendChoice::Roder => {}
            Ok(result) => {
                if result.compacted {
                    self.timeline
                        .push_compaction_result(super::format_compaction_completed(
                            Some(result.estimated_tokens_before),
                            Some(result.estimated_tokens_after),
                            None,
                        ));
                } else {
                    let reason = result
                        .reason
                        .unwrap_or_else(|| "nothing to compact".to_string());
                    self.timeline.push_compaction_result(skipped(&reason));
                }
            }
            Err(err) => self.record_error(format!("thread/compact failed: {err}")),
        }
        self.push_event(format!(
            "slash command: /compact{}",
            slash_command_suffix(args)
        ));
    }
}

async fn thread_compact<C: AppClient>(
    client: &C,
    params: ThreadCompactParams,
) -> anyhow::Result<ThreadCompactResult> {
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("thread/compact")),
            method: "thread/compact".to_string(),
            params: Some(serde_json::to_value(params)?),
        })
        .await;
    decode_response(res)
}
