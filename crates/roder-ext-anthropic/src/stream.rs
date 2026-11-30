use std::time::Duration;

use roder_api::inference::{InferenceEvent, InferenceEventStream};
use roder_api::reliability::ReliabilityRequestPolicy;
use roder_api::tools::ToolSpec;
use serde_json::Value;

use crate::sse::AnthropicStreamState;
use crate::sse_driver::{SseStreamParser, SseTurnConfig, build_stream_client, start_sse_stream};

pub const ANTHROPIC_MESSAGES_URL: &str = "https://api.anthropic.com/v1/messages";
const DEFAULT_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const STREAM_IDLE_TIMEOUT_ENV: &str = "RODER_ANTHROPIC_STREAM_IDLE_TIMEOUT_MS";

/**
 * The read timeout turns a stalled-but-TCP-alive connection into a stream
 * error: interactive profiles run without a turn deadline, so the host can
 * only recover when the stream itself errors. Anthropic sends periodic ping
 * frames, so a healthy stream never goes silent for the full timeout.
 */
pub fn anthropic_stream_client() -> anyhow::Result<reqwest::Client> {
    build_stream_client(STREAM_IDLE_TIMEOUT_ENV, DEFAULT_STREAM_IDLE_TIMEOUT)
}

pub struct AnthropicTurnRequest {
    pub client: reqwest::Client,
    pub url: String,
    pub api_key: String,
    pub betas: Vec<String>,
    pub body: Value,
    pub policy: ReliabilityRequestPolicy,
}

impl AnthropicTurnRequest {
    fn into_sse_config(self) -> SseTurnConfig {
        let mut headers = vec![
            ("x-api-key".to_string(), self.api_key),
            ("anthropic-version".to_string(), "2023-06-01".to_string()),
        ];
        if !self.betas.is_empty() {
            headers.push(("anthropic-beta".to_string(), self.betas.join(",")));
        }
        SseTurnConfig {
            provider_name: "Anthropic",
            client: self.client,
            url: self.url,
            headers,
            body: self.body,
            policy: self.policy,
        }
    }
}

impl SseStreamParser for AnthropicStreamState {
    fn push_sse_frame(
        &mut self,
        frame: &roder_api::sse::SseFrame,
    ) -> anyhow::Result<Vec<InferenceEvent>> {
        AnthropicStreamState::push_sse_frame(self, frame)
    }

    fn is_terminal(&self) -> bool {
        self.terminal
    }

    fn finish_on_eof(self, _received_any_frame: bool) -> anyhow::Result<Vec<InferenceEvent>> {
        anyhow::bail!("Anthropic stream closed before message_stop")
    }

    fn trailing_parse_error_context(&self) -> &'static str {
        "Anthropic stream closed before message_stop"
    }

    fn frame_cap_error(&self, max_bytes: usize) -> anyhow::Error {
        anyhow::anyhow!("Anthropic SSE frame exceeded {max_bytes} bytes without a frame delimiter")
    }
}

/// Sends the first request and returns the retrying event stream for the turn.
pub async fn start_anthropic_stream(
    turn: AnthropicTurnRequest,
    tools: Vec<ToolSpec>,
) -> anyhow::Result<InferenceEventStream> {
    start_sse_stream(turn.into_sse_config(), move || {
        AnthropicStreamState::new(tools.clone())
    })
    .await
}

#[cfg(test)]
#[path = "stream_test_server.rs"]
mod test_server;

#[cfg(test)]
#[path = "stream_tests.rs"]
mod tests;
