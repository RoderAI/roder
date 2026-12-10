use roder_api::catalog::{PROVIDER_BEDROCK, models_for_provider};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceEngine, InferenceEventStream,
    InferenceProviderContext, InferenceProviderMetadata, InferenceTurnContext, ModelDescriptor,
    ProviderAuthType,
};

use crate::auth::{
    BedrockConfig, converse_stream_url, resolve_base_url, resolve_region_and_credentials,
};
use crate::mapping::build_converse_request;
use crate::stream::{BedrockTurnRequest, bedrock_stream_client, start_bedrock_stream};

pub const BEDROCK_PROVIDER_ID: &str = PROVIDER_BEDROCK;

/// Amazon Bedrock ConverseStream inference engine.
pub struct BedrockEngine {
    config: BedrockConfig,
}

impl BedrockEngine {
    pub fn new(config: BedrockConfig) -> Self {
        Self { config }
    }
}

#[async_trait::async_trait]
impl InferenceEngine for BedrockEngine {
    fn id(&self) -> InferenceEngineId {
        BEDROCK_PROVIDER_ID.to_string()
    }

    fn prompt_cache_lifetime(
        &self,
        request: &AgentInferenceRequest,
    ) -> Option<std::time::Duration> {
        crate::mapping::bedrock_is_anthropic_model(&request.model.model)
            .then_some(std::time::Duration::from_secs(300))
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities {
            streaming: true,
            tool_calls: true,
            parallel_tool_calls: true,
            reasoning_summaries: true,
            structured_output: false,
            image_input: true,
            prompt_cache: true,
            provider_metadata: true,
            tool_search: false,
        }
    }

    fn tool_result_image_input(&self, _model: &str) -> bool {
        true
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: "Amazon Bedrock".to_string(),
            description: Some(
                "Amazon Bedrock ConverseStream inference with AWS SigV4 and bearer API keys"
                    .to_string(),
            ),
            auth_type: ProviderAuthType::ApiKey,
            auth_label: Some("AWS SigV4 / Bedrock Bearer".to_string()),
            auth_configured: Some(self.config.looks_configured()),
            recommended: false,
            sort_order: 42,
        }
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(models_for_provider(PROVIDER_BEDROCK, false))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let auth = resolve_region_and_credentials(&self.config).await?;
        let base_url = resolve_base_url(&self.config, auth.region());
        let url = converse_stream_url(&base_url, &request.model.model);
        let (body, mapper) = build_converse_request(&request);
        let client = bedrock_stream_client(self.config.resolved_force_http1())?;
        start_bedrock_stream(BedrockTurnRequest {
            client,
            url,
            auth,
            body,
            mapper,
            policy: request.runtime.reliability.clone().unwrap_or_default(),
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    use roder_api::inference::{
        InferenceEvent, InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig,
        RuntimeHints,
    };
    use roder_api::reliability::ReliabilityRequestPolicy;
    use roder_api::tools::{ToolChoice, ToolSpec};
    use roder_api::transcript::{TranscriptItem, UserMessage};
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn event_frame(event_type: &str, payload: Value) -> Vec<u8> {
        let mut headers = Vec::new();
        for (k, v) in [
            (":message-type", "event"),
            (":event-type", event_type),
            (":content-type", "application/json"),
        ] {
            headers.push(k.len() as u8);
            headers.extend_from_slice(k.as_bytes());
            headers.push(7);
            headers.extend_from_slice(&(v.len() as u16).to_be_bytes());
            headers.extend_from_slice(v.as_bytes());
        }
        let body = serde_json::to_vec(&payload).unwrap();
        let total = 16 + headers.len() + body.len();
        let mut prelude = Vec::with_capacity(8);
        prelude.extend_from_slice(&(total as u32).to_be_bytes());
        prelude.extend_from_slice(&(headers.len() as u32).to_be_bytes());
        let prelude_crc = crc32fast::hash(&prelude);
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&prelude);
        out.extend_from_slice(&prelude_crc.to_be_bytes());
        out.extend_from_slice(&headers);
        out.extend_from_slice(&body);
        let msg_crc = crc32fast::hash(&out);
        out.extend_from_slice(&msg_crc.to_be_bytes());
        out
    }

    async fn spawn_mock_bedrock(status_sequence: Vec<u16>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen_clone = seen.clone();
        tokio::spawn(async move {
            for status in status_sequence {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let mut buf = vec![0_u8; 65536];
                let n = stream.read(&mut buf).await.unwrap();
                seen_clone
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf[..n]).into_owned());
                if status != 200 {
                    let resp = format!(
                        "HTTP/1.1 {status} Error\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}"
                    );
                    stream.write_all(resp.as_bytes()).await.unwrap();
                    continue;
                }
                let mut payload = Vec::new();
                payload.extend_from_slice(&event_frame(
                    "contentBlockStart",
                    json!({
                        "contentBlockIndex": 0,
                        "start": { "toolUse": { "toolUseId": "tu_1", "name": "discovery_read" } }
                    }),
                ));
                payload.extend_from_slice(&event_frame(
                    "contentBlockDelta",
                    json!({
                        "contentBlockIndex": 0,
                        "delta": { "toolUse": { "input": "{\"path\":\"src/lib.rs\"}" } }
                    }),
                ));
                payload.extend_from_slice(&event_frame(
                    "contentBlockStop",
                    json!({ "contentBlockIndex": 0 }),
                ));
                payload.extend_from_slice(&event_frame(
                    "contentBlockDelta",
                    json!({ "contentBlockIndex": 1, "delta": { "text": "Done" } }),
                ));
                payload.extend_from_slice(&event_frame(
                    "contentBlockStop",
                    json!({ "contentBlockIndex": 1 }),
                ));
                payload.extend_from_slice(&event_frame(
                    "messageStop",
                    json!({ "stopReason": "end_turn" }),
                ));
                payload.extend_from_slice(&event_frame(
                    "metadata",
                    json!({
                        "usage": {
                            "inputTokens": 5,
                            "outputTokens": 3,
                            "cacheReadInputTokens": 2,
                            "cacheWriteInputTokens": 1
                        }
                    }),
                ));
                let head = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/vnd.amazon.eventstream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    payload.len()
                );
                stream.write_all(head.as_bytes()).await.unwrap();
                stream.write_all(&payload).await.unwrap();
            }
        });
        (format!("http://{addr}"), seen)
    }

    #[tokio::test]
    async fn streams_with_sigv4_resigning_on_retry_and_unsanitizes_tools() {
        let (endpoint, requests) = spawn_mock_bedrock(vec![429, 200]).await;
        let engine = BedrockEngine::new(BedrockConfig {
            access_key_id: Some("AKIATESTONLY".into()),
            secret_access_key: Some("secret-only".into()),
            region: Some("eu-central-1".into()),
            base_url: Some(endpoint),
            force_http1: true,
            ..BedrockConfig::default()
        });
        let request = AgentInferenceRequest {
            model: ModelSelection::roder(
                PROVIDER_BEDROCK,
                "global.anthropic.claude-sonnet-4-5-20250929-v1:0",
            ),
            instructions: InstructionBundle::default(),
            transcript: vec![TranscriptItem::UserMessage(UserMessage::text("Check"))],
            tools: vec![ToolSpec {
                name: "discovery.read".into(),
                description: "Read file".into(),
                parameters: json!({"type":"object"}),
            }],
            tool_choice: ToolChoice::Auto,
            reasoning: ReasoningConfig::default(),
            output: OutputConfig::default(),
            runtime: RuntimeHints {
                reliability: Some(ReliabilityRequestPolicy {
                    provider_retry_max_attempts: 2,
                    provider_retry_initial_backoff_ms: 1,
                    provider_retry_backoff_factor: 1,
                    ..ReliabilityRequestPolicy::default()
                }),
                ..RuntimeHints::default()
            },
            metadata: json!({}),
        };

        let events: Vec<_> = engine
            .stream_turn(
                InferenceTurnContext {
                    thread_id: "t",
                    turn_id: "1",
                    tool_executor: None,
                },
                request,
            )
            .await
            .unwrap()
            .collect::<Vec<_>>()
            .await
            .into_iter()
            .map(Result::unwrap)
            .collect();

        let captured = requests.lock().unwrap();
        assert_eq!(captured.len(), 2);
        for req in captured.iter() {
            assert!(req.contains(
                "POST /model/global.anthropic.claude-sonnet-4-5-20250929-v1%3A0/converse-stream"
            ));
            assert!(req.contains("AWS4-HMAC-SHA256 Credential=AKIATESTONLY/"));
        }
        assert!(events.iter().any(|ev| matches!(
            ev,
            InferenceEvent::ToolCallCompleted(c) if c.name == "discovery.read"
        )));
        assert!(events.iter().any(|ev| matches!(
            ev,
            InferenceEvent::Usage(u) if u.prompt_tokens == 8 && u.cached_prompt_tokens == 2
        )));
        assert!(matches!(
            events.last(),
            Some(InferenceEvent::Completed(m)) if m.stop_reason.as_deref() == Some("stop")
        ));
    }
}
