use super::*;

pub(super) struct TaskLedgerCompletionGateEngine {
    pub(super) calls: StdMutex<u32>,
    pub(super) requests: Arc<StdMutex<Vec<AgentInferenceRequest>>>,
}

#[async_trait::async_trait]
impl InferenceEngine for TaskLedgerCompletionGateEngine {
    fn id(&self) -> String {
        roder_api::catalog::PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            roder_api::catalog::PROVIDER_MOCK,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        self.requests.lock().unwrap().push(request);
        let mut calls = self.calls.lock().unwrap();
        *calls += 1;
        let events = match *calls {
            1 => vec![Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: "ledger-open".to_string(),
                name: TASK_LEDGER_TOOL_NAME.to_string(),
                arguments: serde_json::json!({
                    "tasks": [
                        {
                            "id": "inspect",
                            "content": "Inspect local assets",
                            "status": "completed",
                            "evidence": "listed workspace"
                        },
                        {
                            "id": "write",
                            "content": "Write /app/result.txt",
                            "status": "pending"
                        }
                    ],
                    "requireCompletionEvidence": true
                })
                .to_string(),
            }))],
            3 => vec![Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: "ledger-complete".to_string(),
                name: TASK_LEDGER_TOOL_NAME.to_string(),
                arguments: serde_json::json!({
                    "tasks": [
                        {
                            "id": "inspect",
                            "content": "Inspect local assets",
                            "status": "completed",
                            "evidence": "listed workspace"
                        },
                        {
                            "id": "write",
                            "content": "Write /app/result.txt",
                            "status": "completed",
                            "evidence": "wrote answer"
                        }
                    ],
                    "requireCompletionEvidence": true
                })
                .to_string(),
            }))],
            _ => vec![Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "final".to_string(),
                phase: None,
            }))],
        };
        Ok(Box::pin(stream::iter(events.into_iter().chain(
            std::iter::once(Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".to_string()),
                provider_response_id: None,
            }))),
        ))))
    }
}

pub(super) struct VerificationGateEngine {
    pub(super) calls: StdMutex<u32>,
}

#[async_trait::async_trait]
impl InferenceEngine for VerificationGateEngine {
    fn id(&self) -> String {
        roder_api::catalog::PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            roder_api::catalog::PROVIDER_MOCK,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let mut calls = self.calls.lock().unwrap();
        *calls += 1;
        let events = match *calls {
            1 => vec![Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: "write-1".to_string(),
                name: "write_file".to_string(),
                arguments: serde_json::json!({
                    "path": "src/lib.rs",
                    "content": "pub fn answer() -> u8 { 42 }\n"
                })
                .to_string(),
            }))],
            2 => vec![Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "done too early".to_string(),
                phase: None,
            }))],
            3 if request.transcript.iter().any(|item| {
                matches!(
                    item,
                    TranscriptItem::UserMessage(message)
                        if message.text.contains("Verification gate blocked final completion")
                )
            }) =>
            {
                vec![Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: "verify-1".to_string(),
                    name: crate::verification_gate::VERIFICATION_TOOL_NAME.to_string(),
                    arguments: serde_json::json!({
                        "originalTask": "write code",
                        "changedFiles": ["src/lib.rs"],
                        "toolEvidence": ["write_file wrote src/lib.rs"],
                        "testsRun": ["cargo test -p roder-core verification_gate"],
                        "openGaps": [],
                        "status": "completed"
                    })
                    .to_string(),
                }))]
            }
            _ => vec![Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "verified final".to_string(),
                phase: None,
            }))],
        };
        Ok(Box::pin(stream::iter(events.into_iter().chain(
            std::iter::once(Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".to_string()),
                provider_response_id: None,
            }))),
        ))))
    }
}

pub(super) struct SpeedPolicyEngine {
    pub(super) calls: StdMutex<u32>,
    pub(super) requests: Arc<StdMutex<Vec<AgentInferenceRequest>>>,
}

#[async_trait::async_trait]
impl InferenceEngine for SpeedPolicyEngine {
    fn id(&self) -> String {
        roder_api::catalog::PROVIDER_OPENAI.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            roder_api::catalog::PROVIDER_OPENAI,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        self.requests.lock().unwrap().push(request.clone());
        let mut calls = self.calls.lock().unwrap();
        *calls += 1;
        let events = match *calls {
            1 => vec![Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: "write-1".to_string(),
                name: "write_file".to_string(),
                arguments: serde_json::json!({
                    "path": "src/lib.rs",
                    "content": "pub fn answer() -> u8 { 42 }\n"
                })
                .to_string(),
            }))],
            3 if request.transcript.iter().any(|item| {
                matches!(
                    item,
                    TranscriptItem::UserMessage(message)
                        if message.text.contains("Verification gate blocked final completion")
                )
            }) =>
            {
                vec![Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: "verify-1".to_string(),
                    name: crate::verification_gate::VERIFICATION_TOOL_NAME.to_string(),
                    arguments: serde_json::json!({
                        "originalTask": "write code",
                        "changedFiles": ["src/lib.rs"],
                        "toolEvidence": ["write_file wrote src/lib.rs"],
                        "testsRun": ["cargo test -p roder-core speed_policy"],
                        "openGaps": [],
                        "status": "completed"
                    })
                    .to_string(),
                }))]
            }
            _ => vec![Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "done".to_string(),
                phase: None,
            }))],
        };
        Ok(Box::pin(stream::iter(events.into_iter().chain(
            std::iter::once(Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".to_string()),
                provider_response_id: None,
            }))),
        ))))
    }
}
