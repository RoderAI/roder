use std::path::{Path, PathBuf};
use std::sync::Arc;

use roder_api::catalog::PROVIDER_MOCK;
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::skills::{SkillExposure, SkillSelector};
use roder_api::transcript::{AssistantMessage, UserMessage};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;
use roder_skills::{SkillConfigRule, SkillRegistry, SkillRegistryOptions, SkillRoot};

use crate::compaction::CompactionOptions;
use crate::fake_provider::FakeInferenceEngine;
use crate::runtime::{
    DEFAULT_EXTERNAL_TOOL_TIMEOUT_SECONDS, Runtime, RuntimeConfig, StartTurnRequest,
};

use super::*;

#[tokio::test]
async fn skills_context_renders_global_index_and_direct_invocation() {
    let workspace = fixture_dir("skills-context");
    write_skill(
        &workspace.join(".agents/skills/review"),
        "review",
        "Review code changes",
        SkillExposure::Global,
    );
    let skills = SkillRegistry::load(SkillRegistryOptions {
        workspace: workspace.clone(),
        include_builtins: true,
        roots: vec![SkillRoot::workspace(
            workspace.join(".agents/skills"),
            "workspace://.agents/skills",
        )],
        workflow_imports: Vec::new(),
        config_rules: Vec::new(),
    });
    let runtime = runtime_with_skills(skills).await;
    let mut events = runtime.subscribe_events();

    let transcript = runtime
        .transcript_for_turn(
            &turn_request("thread-skills", "please use ${vcs-snapshot}"),
            &"turn-skills".to_string(),
        )
        .await
        .unwrap();
    let texts = transcript_texts(&transcript);
    let index = texts
        .iter()
        .find(|text| text.starts_with("<skills>"))
        .expect("global skill index");

    assert!(index.contains("review"));
    assert!(index.contains("roder-config"));
    assert!(!index.contains("vcs-snapshot"));
    let visible = index.matches("<skill name=\"").count() as u64;
    assert!(texts.iter().any(|text| {
        text.starts_with("<skill name=\"vcs-snapshot\"") && text.contains("VCS status")
    }));
    let emitted = drain_events(&mut events);
    assert!(emitted.iter().any(|event| {
        matches!(
            event,
            RoderEvent::SkillIndexRendered(rendered)
                if rendered.rendered_count == visible && rendered.hidden_count >= 1
        )
    }));
    assert!(emitted.iter().any(|event| {
        matches!(
            event,
            RoderEvent::SkillInvoked(invoked)
                if invoked.descriptor.name == "vcs-snapshot"
        )
    }));
}

#[tokio::test]
async fn skills_disabled_direct_skill_does_not_inject() {
    let skills = SkillRegistry::load(SkillRegistryOptions {
        workspace: PathBuf::new(),
        include_builtins: true,
        roots: Vec::new(),
        workflow_imports: Vec::new(),
        config_rules: vec![SkillConfigRule {
            name: Some("vcs-snapshot".to_string()),
            path: None,
            enabled: Some(false),
            exposure: None,
        }],
    });
    let runtime = runtime_with_skills(skills).await;
    let mut events = runtime.subscribe_events();

    let transcript = runtime
        .transcript_for_turn(
            &turn_request("thread-disabled", "please use ${vcs-snapshot}"),
            &"turn-disabled".to_string(),
        )
        .await
        .unwrap();
    let texts = transcript_texts(&transcript);

    assert!(!texts.iter().any(|text| {
        text.starts_with("<skill name=\"vcs-snapshot\"") && text.contains("VCS status")
    }));
    let emitted = drain_events(&mut events);
    assert!(emitted.iter().any(|event| {
        matches!(
            event,
            RoderEvent::SkillSkipped(skipped)
                if skipped.selector == (SkillSelector::Name { name: "vcs-snapshot".to_string() })
                    && skipped.reason.contains("disabled")
        )
    }));
}

#[tokio::test]
async fn context_compaction_writes_history_artifact_and_emits_metrics() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let thread_root =
        std::env::temp_dir().join(format!("roder-thread-artifacts-{}", uuid::Uuid::new_v4()));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            default_provider: PROVIDER_MOCK.to_string(),
            default_model: "mock".to_string(),
            reasoning: None,
            verbosity: None,
            auto_compact_token_limit: Some(1),
            model_context_window: None,
            model_auto_compact_token_limits: Default::default(),
            custom_chat_providers: std::collections::HashMap::new(),
            file_backed_dynamic_context: true,
            hosted_web_search: roder_api::inference::HostedWebSearchConfig::disabled(),
            tool_search: Default::default(),
            provider_tool_search: std::collections::HashMap::new(),
            model_tool_search: std::collections::HashMap::new(),
            model_edit_tools: std::collections::HashMap::new(),
            model_parallel_tool_calls: std::collections::HashMap::new(),
            model_profiles: std::collections::HashMap::new(),
            tool_allowlist: Vec::new(),
            external_tool_timeout_seconds: DEFAULT_EXTERNAL_TOOL_TIMEOUT_SECONDS,
            command_shell: roder_api::command_shell::default_command_shell(),
            workspace: None,
            policy_mode: roder_api::policy_mode::PolicyMode::Default,
            agent_swarm_mode: false,
            ultra_mode: false,
            runtime_profile: roder_api::inference::RuntimeProfile::Interactive,
            inference_router: crate::inference_routing::RuntimeInferenceRouterConfig::default(),
            speed_policy: Default::default(),
            dynamic_workflows: Default::default(),
            reliability: Default::default(),
            turn_deadline_seconds: None,
            remote_runner_destination: None,
            team_data_dir: None,
            roadmap_data_dir: None,
            media_generation: Default::default(),
            review: Default::default(),
        },
    )
    .unwrap();
    let thread_id = runtime
        .create_thread(Some("Context compaction".to_string()))
        .await
        .unwrap()
        .thread_id;
    let mut events = runtime.subscribe_events();
    let compacted = runtime
        .compact_transcript_if_needed(
            &thread_id,
            &"turn".to_string(),
            PROVIDER_MOCK,
            "mock",
            vec![
                TranscriptItem::UserMessage(UserMessage {
                    text: "very large old context".repeat(20),
                    images: Vec::new(),
                }),
                TranscriptItem::AssistantMessage(AssistantMessage {
                    text: "old answer".to_string(),
                    phase: None,
                }),
                TranscriptItem::UserMessage(UserMessage {
                    text: "current prompt".to_string(),
                    images: Vec::new(),
                }),
            ],
            CompactionOptions::default(),
        )
        .await
        .unwrap();

    assert!(matches!(
        &compacted[0],
        TranscriptItem::ContextCompaction(summary)
            if summary.summary.contains("Previous transcript was compacted")
                && summary.summary.contains("read_artifact")
    ));
    assert!(compacted.iter().any(|item| matches!(
        item,
        TranscriptItem::UserMessage(message) if message.text == "current prompt"
    )));
    let artifacts = runtime
        .context_artifacts()
        .list_artifacts(&thread_id)
        .unwrap();
    let history = artifacts
        .iter()
        .find(|artifact| artifact.kind == roder_api::artifacts::ContextArtifactKind::ChatHistory)
        .unwrap();
    let grep = runtime
        .context_artifacts()
        .grep_artifact(&thread_id, &history.id, "old answer", 0, 10)
        .unwrap();
    assert_eq!(grep.total_matches, 1);
    assert!(
        history.store_path.starts_with(
            thread_root
                .join(&thread_id)
                .join("artifacts")
                .join("turn")
                .to_string_lossy()
                .as_ref()
        )
    );
    let emitted = drain_events(&mut events);
    assert!(emitted.iter().any(|event| {
        matches!(
            event,
            RoderEvent::ContextCompactionRecorded(recorded)
                if recorded.original_item_count == 3
                    && recorded.compacted_item_count >= 2
                    && recorded.original_estimated_tokens > 0
                    && recorded.compacted_estimated_tokens > 0
                    && recorded.file_backed
        )
    }));
    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn openai_server_side_compaction_models_skip_local_summary_compaction() {
    struct OpenAiTestEngine;

    #[async_trait::async_trait]
    impl roder_api::inference::InferenceEngine for OpenAiTestEngine {
        fn id(&self) -> String {
            roder_api::catalog::PROVIDER_OPENAI.to_string()
        }
        fn capabilities(&self) -> roder_api::inference::InferenceCapabilities {
            FakeInferenceEngine.capabilities()
        }
        async fn list_models(
            &self,
            ctx: roder_api::inference::InferenceProviderContext<'_>,
        ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
            FakeInferenceEngine.list_models(ctx).await
        }
        async fn stream_turn(
            &self,
            ctx: roder_api::inference::InferenceTurnContext<'_>,
            request: roder_api::inference::AgentInferenceRequest,
        ) -> anyhow::Result<roder_api::inference::InferenceEventStream> {
            FakeInferenceEngine.stream_turn(ctx, request).await
        }
    }

    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(OpenAiTestEngine));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
            default_model: "gpt-5.5".to_string(),
            reasoning: None,
            verbosity: None,
            auto_compact_token_limit: Some(1),
            model_context_window: None,
            model_auto_compact_token_limits: Default::default(),
            custom_chat_providers: std::collections::HashMap::new(),
            file_backed_dynamic_context: true,
            hosted_web_search: roder_api::inference::HostedWebSearchConfig::disabled(),
            tool_search: Default::default(),
            provider_tool_search: std::collections::HashMap::new(),
            model_tool_search: std::collections::HashMap::new(),
            model_edit_tools: std::collections::HashMap::new(),
            model_parallel_tool_calls: std::collections::HashMap::new(),
            model_profiles: std::collections::HashMap::new(),
            tool_allowlist: Vec::new(),
            external_tool_timeout_seconds: DEFAULT_EXTERNAL_TOOL_TIMEOUT_SECONDS,
            command_shell: roder_api::command_shell::default_command_shell(),
            workspace: None,
            policy_mode: roder_api::policy_mode::PolicyMode::Default,
            agent_swarm_mode: false,
            ultra_mode: false,
            runtime_profile: roder_api::inference::RuntimeProfile::Interactive,
            inference_router: crate::inference_routing::RuntimeInferenceRouterConfig::default(),
            speed_policy: Default::default(),
            dynamic_workflows: Default::default(),
            reliability: Default::default(),
            turn_deadline_seconds: None,
            remote_runner_destination: None,
            team_data_dir: None,
            roadmap_data_dir: None,
            media_generation: Default::default(),
            review: Default::default(),
        },
    )
    .unwrap();
    let transcript = vec![
        TranscriptItem::UserMessage(UserMessage {
            text: "very large old context".repeat(20),
            images: Vec::new(),
        }),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "old answer".to_string(),
            phase: None,
        }),
        TranscriptItem::UserMessage(UserMessage {
            text: "current prompt".to_string(),
            images: Vec::new(),
        }),
    ];

    let compacted = runtime
        .compact_transcript_if_needed(
            &"thread".to_string(),
            &"turn".to_string(),
            roder_api::catalog::PROVIDER_OPENAI,
            "gpt-5.5",
            transcript.clone(),
            CompactionOptions::default(),
        )
        .await
        .unwrap();

    assert_eq!(compacted, transcript);
}

pub(super) fn test_workspace() -> String {
    std::env::current_dir().unwrap().display().to_string()
}

pub(super) fn drain_events(rx: &mut roder_api::events::EventReceiver) -> Vec<RoderEvent> {
    let mut events = Vec::new();
    loop {
        match rx.try_recv() {
            Ok(envelope) => events.push(envelope.event),
            Err(tokio::sync::broadcast::error::TryRecvError::Empty) => break,
            Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => continue,
            Err(tokio::sync::broadcast::error::TryRecvError::Closed) => break,
        }
    }
    events
}

pub(super) async fn runtime_with_skills(skills: SkillRegistry) -> Runtime {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap();
    runtime.set_skills(skills).await;
    runtime
}

pub(super) fn turn_request(thread_id: &str, message: &str) -> StartTurnRequest {
    StartTurnRequest {
        thread_id: thread_id.to_string(),
        message: message.to_string(),
        images: Vec::new(),
        provider_override: None,
        model_override: None,
        reasoning_override: None,
        workspace: test_workspace(),
        instructions: Default::default(),
        developer_context: None,
        task_ledger_required: false,
        service_tier_override: None,
    }
}

pub(super) fn transcript_texts(transcript: &[TranscriptItem]) -> Vec<&str> {
    transcript
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::UserMessage(message) => Some(message.text.as_str()),
            _ => None,
        })
        .collect()
}

pub(super) fn write_skill(dir: &Path, name: &str, description: &str, exposure: SkillExposure) {
    std::fs::create_dir_all(dir).unwrap();
    let exposure = match exposure {
        SkillExposure::Global => "global",
        SkillExposure::DirectOnly => "direct_only",
    };
    std::fs::write(
        dir.join("SKILL.md"),
        format!(
            "---\nname: {name}\ndescription: {description}\nexposure: {exposure}\n---\nBody for {name}\n"
        ),
    )
    .unwrap();
}

pub(super) fn fixture_dir(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("roder-core-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    root
}
