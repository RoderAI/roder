//! Request-level checks for the Codex V2 delegation preset: the agent-control
//! workflow is sent only while delegation is proactive, and the one-line
//! explicit-request-only policy only when the request can spawn agents.

use super::*;

use futures::stream;
use roder_api::catalog::{PROVIDER_OPENAI, REASONING_MEDIUM};
use roder_api::inference::{CompletionMetadata, MessageDelta};
use std::sync::Mutex as StdMutex;

const AGENT_CONTROL: &str = "Agent-control workflow:";
const EXPLICIT_ONLY: &str = "Do not spawn sub-agents unless";
const PROACTIVE: &str = "Proactive multi-agent delegation is active";

struct CapturingOpenAiEngine {
    requests: Arc<StdMutex<Vec<AgentInferenceRequest>>>,
}

#[async_trait::async_trait]
impl InferenceEngine for CapturingOpenAiEngine {
    fn id(&self) -> String {
        PROVIDER_OPENAI.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            PROVIDER_OPENAI,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        self.requests.lock().unwrap().push(request);
        Ok(Box::pin(stream::iter(vec![
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "done".to_string(),
                phase: None,
            })),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".to_string()),
                provider_response_id: None,
            })),
        ])))
    }
}

struct SolRequest<'a> {
    reasoning: &'a str,
    agent_swarm_mode: bool,
    tool_allowlist: Vec<String>,
}

impl SolRequest<'_> {
    fn at(reasoning: &str) -> SolRequest<'_> {
        SolRequest {
            reasoning,
            agent_swarm_mode: false,
            tool_allowlist: Vec::new(),
        }
    }
}

/// Runs one turn on openai/gpt-6.2-sol and returns the request it sent.
async fn sol_round_request(params: SolRequest<'_>) -> AgentInferenceRequest {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-codex-v2-instructions-{}",
        uuid::Uuid::new_v4()
    ));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingOpenAiEngine {
        requests: requests.clone(),
    }));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: PROVIDER_OPENAI.to_string(),
                default_model: "gpt-6.2-sol".to_string(),
                reasoning: Some(params.reasoning.to_string()),
                agent_swarm_mode: params.agent_swarm_mode,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let thread = runtime
        .create_thread_with(CreateThreadRequest {
            title: Some("Codex V2 instructions".to_string()),
            workspace: std::env::current_dir().unwrap().display().to_string(),
            workspace_id: None,
            root_id: None,
            provider: None,
            model: None,
            selection_mode: None,
            tool_allowlist: params.tool_allowlist,
            service_tier: None,
            developer_instructions: None,
            external_tools: Vec::new(),
            runner: None,
        })
        .await
        .unwrap();
    let mut events = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: thread.thread_id.clone(),
            message: "hello".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: std::env::current_dir().unwrap().display().to_string(),
            instructions: InstructionBundle::default(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = events.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::TurnCompleted(_) => break,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .expect("turn must complete");
    let _ = std::fs::remove_dir_all(thread_root);
    requests.lock().unwrap().first().cloned().expect("request")
}

fn developer(request: &AgentInferenceRequest) -> &str {
    request
        .instructions
        .developer
        .as_deref()
        .unwrap_or_default()
}

fn has_tool(request: &AgentInferenceRequest, name: &str) -> bool {
    request.tools.iter().any(|spec| spec.name == name)
}

#[tokio::test]
async fn sol_default_effort_sends_explicit_only_line_without_agent_control() {
    let request = sol_round_request(SolRequest::at(REASONING_MEDIUM)).await;
    assert!(has_tool(&request, "spawn_agent"));
    let developer = developer(&request);
    assert!(developer.contains(EXPLICIT_ONLY));
    assert!(!developer.contains(AGENT_CONTROL));
    assert!(!developer.contains(PROACTIVE));
}

#[tokio::test]
async fn sol_ultra_effort_keeps_agent_control_workflow() {
    let request = sol_round_request(SolRequest::at(REASONING_ULTRA)).await;
    let developer = developer(&request);
    assert!(developer.contains(PROACTIVE));
    assert!(developer.contains(AGENT_CONTROL));
    assert!(!developer.contains(EXPLICIT_ONLY));
}

#[tokio::test]
async fn sol_swarm_mode_keeps_agent_control_workflow() {
    let request = sol_round_request(SolRequest {
        agent_swarm_mode: true,
        ..SolRequest::at(REASONING_MEDIUM)
    })
    .await;
    let developer = developer(&request);
    assert!(developer.contains(PROACTIVE));
    assert!(developer.contains(AGENT_CONTROL));
}

#[tokio::test]
async fn sol_without_spawn_agent_gets_no_delegation_preset() {
    let request = sol_round_request(SolRequest {
        tool_allowlist: vec!["shell".to_string()],
        ..SolRequest::at(REASONING_MEDIUM)
    })
    .await;
    assert!(!has_tool(&request, "spawn_agent"));
    let developer = developer(&request);
    assert!(!developer.contains(EXPLICIT_ONLY));
    assert!(!developer.contains(AGENT_CONTROL));
}

#[tokio::test]
async fn tool_guidance_tracks_request_tools() {
    // This registry has no coding-tool extensions, so the default tool set
    // carries only the runtime-native tools (including `subscribe_event`).
    // Edit and discovery families are covered by the tool_guidance unit tests.
    for (allowlist, expect_follow_ups) in [(Vec::new(), true), (vec!["shell".to_string()], false)] {
        let request = sol_round_request(SolRequest {
            tool_allowlist: allowlist,
            ..SolRequest::at(REASONING_MEDIUM)
        })
        .await;
        assert_eq!(has_tool(&request, "subscribe_event"), expect_follow_ups);
        let developer = developer(&request);
        assert_eq!(
            developer.contains("## Follow-ups And Scheduled Events"),
            has_tool(&request, "subscribe_event")
        );
        assert_eq!(
            developer.contains("Prefer the dedicated file-editing tool"),
            ["apply_patch", "edit", "multi_edit", "write_file"]
                .iter()
                .any(|name| has_tool(&request, name))
        );
        assert_eq!(
            developer.contains("`discovery_list`"),
            has_tool(&request, "discovery.list")
        );
        assert!(!developer.contains("`discovery.list`"));
    }
}
