use roder_api::backend::BackendSessionStats;
use roder_app_client::AppClient;
use roder_protocol::{JsonRpcRequest, ThreadStatsParams, ThreadStatsResult};

use super::{TuiApp, decode_response};

impl<C: AppClient> TuiApp<C> {
    pub(super) async fn run_pi_stats_slash_command(&mut self, args: &str) {
        if !args.trim().is_empty() {
            self.record_error("Usage: /stats".into());
            return;
        }
        let params = ThreadStatsParams {
            thread_id: self.thread_id.clone(),
        };
        let response = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(serde_json::json!("thread/stats")),
                method: "thread/stats".into(),
                params: Some(serde_json::json!(params)),
            })
            .await;
        match decode_response::<ThreadStatsResult>(response) {
            Ok(result) => self.timeline.push_system(format_pi_stats(&result.stats)),
            Err(error) => self.record_error(format!("thread/stats failed: {error}")),
        }
    }
}

fn format_pi_stats(stats: &BackendSessionStats) -> String {
    let tokens = &stats.tokens;
    let context = match &stats.context_usage {
        Some(context) => match (context.tokens, context.percent) {
            (Some(tokens), Some(percent)) => {
                format!(
                    "{tokens} / {} tokens ({percent:.1}%)",
                    context.context_window
                )
            }
            (Some(tokens), None) => format!("{tokens} / {} tokens", context.context_window),
            (None, _) => format!("pending estimate ({} token window)", context.context_window),
        },
        None => "unavailable".into(),
    };
    format!(
        "Pi session: {} messages ({} user, {} assistant), {} tool calls, {} tool results\n\
         Tokens: {} total, {} input, {} output, {} cache read, {} cache write\n\
         Estimated cost: ${:.4}\n\
         Context: {context}",
        stats.total_messages,
        stats.user_messages,
        stats.assistant_messages,
        stats.tool_calls,
        stats.tool_results,
        tokens.total,
        tokens.input,
        tokens.output,
        tokens.cache_read,
        tokens.cache_write,
        stats.cost,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_session_totals_from_unavailable_context_estimate() {
        let stats: BackendSessionStats = serde_json::from_value(serde_json::json!({
            "userMessages":5,"assistantMessages":8,"toolCalls":7,"toolResults":7,"totalMessages":20,
            "tokens":{"input":50000,"output":10000,"cacheRead":40000,"cacheWrite":5000,"total":105000},
            "cost":0.45,
            "contextUsage":{"tokens":null,"contextWindow":200000,"percent":null}
        })).unwrap();
        let text = format_pi_stats(&stats);
        assert!(text.contains("105000 total"));
        assert!(text.contains("Estimated cost: $0.4500"));
        assert!(text.contains("Context: pending estimate (200000 token window)"));
    }
}
