use std::sync::Arc;

use roder_api::catalog::PROVIDER_MOCK;
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::transcript::{AssistantMessage, ErrorRecord, ToolResultRecord, UserMessage};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;

use crate::compaction::{
    CompactionOptions, build_compaction_record, should_compact_transcript,
    transcript_contains_context_limit_failure, truncate,
};
use crate::fake_provider::FakeInferenceEngine;
use crate::runtime::{DEFAULT_EXTERNAL_TOOL_TIMEOUT_SECONDS, Runtime, RuntimeConfig};

use super::*;

use super::tests::*;

#[test]
fn truncate_does_not_split_multibyte_chars() {
    // An em-dash is 3 bytes; place it so the 240-byte limit lands mid-char.
    let text = format!("{}\u{2014}tail", "a".repeat(238));
    let truncated = truncate(&text);
    assert!(truncated.ends_with("..."));
    // Must not panic and must remain valid UTF-8 below the limit.
    assert!(truncated.len() <= 240 + 3);
}

#[test]
fn prompt_too_long_errors_are_recognized_as_context_limit_failures() {
    for message in [
        "Prompt is too long: 1048576 tokens > 1000000 maximum",
        "API Error: 400 prompt too long",
        "Your input exceeds the context window of this model.",
        r#"xAI Responses error: OpenAI Responses error 400 Bad Request: {"code":"invalid-argument","error":"This model's maximum prompt length is 500000 but the request contains 501133 tokens."}"#,
        "context_length_exceeded",
        "This model's maximum context length is 128000 tokens",
    ] {
        let items = vec![TranscriptItem::Error(ErrorRecord {
            message: message.to_string(),
        })];
        assert!(
            transcript_contains_context_limit_failure(&items),
            "expected context-limit failure for message: {message}"
        );
    }
}

#[tokio::test]
async fn claude_code_models_compact_locally_on_the_fly() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-claude-code-compaction-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            default_provider: PROVIDER_MOCK.to_string(),
            default_model: "mock".to_string(),
            reasoning: None,
            // Force the proactive threshold low so the test does not have to
            // build a million-token transcript. Claude Code models must honor
            // this local threshold because the provider has no server-side
            // compaction of its own.
            auto_compact_token_limit: Some(1),
            model_context_window: None,
            model_auto_compact_token_limits: Default::default(),
            custom_chat_providers: std::collections::HashMap::new(),
            file_backed_dynamic_context: true,
            ..RuntimeConfig::default()
        },
    )
    .unwrap();
    let thread_id = runtime
        .create_thread(Some("Claude Code compaction".to_string()))
        .await
        .unwrap()
        .thread_id;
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
        TranscriptItem::Error(ErrorRecord {
            message: "maximum prompt length".into(),
        }),
    ];

    let compacted = runtime
        .compact_transcript_if_needed(
            &thread_id,
            &"turn".to_string(),
            PROVIDER_MOCK,
            "sonnet",
            transcript,
            CompactionOptions::default(),
        )
        .await
        .unwrap();

    assert!(matches!(
        &compacted[0],
        TranscriptItem::ContextCompaction(summary)
            if summary.summary.contains("Previous transcript was compacted")
    ));
    assert!(compacted.iter().any(|item| matches!(
        item,
        TranscriptItem::UserMessage(message) if message.text == "current prompt"
    )));
    assert!(!transcript_contains_context_limit_failure(&compacted));
    let replayed = runtime
        .prior_transcript(&thread_id, &"next".into())
        .await
        .unwrap();
    assert_eq!(replayed, compacted);
    assert_eq!(
        crate::compaction::trim_to_last_compaction_boundary(replayed),
        compacted
    );
    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn context_window_failure_forces_local_compaction_on_server_side_models() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-context-failure-compaction-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            default_provider: PROVIDER_MOCK.to_string(),
            default_model: "mock".to_string(),
            reasoning: None,
            file_backed_dynamic_context: true,
            ..RuntimeConfig::default()
        },
    )
    .unwrap();
    let thread_id = runtime
        .create_thread(Some("Context failure compaction".to_string()))
        .await
        .unwrap()
        .thread_id;
    let transcript = vec![
        TranscriptItem::UserMessage(UserMessage {
            text: "work already done ".repeat(20),
            images: Vec::new(),
        }),
        TranscriptItem::Error(ErrorRecord {
            message: "Your input exceeds the context window of this model. Please adjust your input and try again."
                .to_string(),
        }),
        TranscriptItem::UserMessage(UserMessage {
            text: "continue".to_string(),
            images: Vec::new(),
        }),
    ];

    let compacted = runtime
        .compact_transcript_if_needed(
            &thread_id,
            &"turn".to_string(),
            PROVIDER_MOCK,
            "gpt-5.5",
            transcript,
            CompactionOptions::default(),
        )
        .await
        .unwrap();

    assert!(matches!(
        &compacted[0],
        TranscriptItem::ContextCompaction(summary)
            if summary.summary.contains("Previous transcript was compacted")
    ));
    assert!(compacted.iter().any(|item| matches!(
        item,
        TranscriptItem::UserMessage(message) if message.text == "continue"
    )));
    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn prune_can_avoid_full_compaction_for_tool_heavy_transcript() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            auto_compact_token_limit: Some(50_000),
            ..RuntimeConfig::default()
        },
    )
    .unwrap();
    let mut events = runtime.subscribe_events();
    let transcript = vec![
        TranscriptItem::UserMessage(UserMessage::text("start")),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "old".to_string(),
            name: Some("grep".to_string()),
            result: "x".repeat(120_000),
            display_payload: None,
            is_error: false,
        }),
        TranscriptItem::UserMessage(UserMessage::text("current")),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "recent-buffer".to_string(),
            name: Some("read".to_string()),
            result: "y".repeat(180_000),
            display_payload: None,
            is_error: false,
        }),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "new".to_string(),
            name: Some("read".to_string()),
            result: "fresh".to_string(),
            display_payload: None,
            is_error: false,
        }),
    ];
    let result = runtime
        .compact_transcript_if_needed(
            &"thread".to_string(),
            &"turn".to_string(),
            PROVIDER_MOCK,
            "mock",
            transcript,
            CompactionOptions::default(),
        )
        .await
        .unwrap();
    assert!(
        !result
            .iter()
            .any(|item| { matches!(item, TranscriptItem::ContextCompaction(_)) })
    );
    let emitted = drain_events(&mut events);
    assert!(emitted.iter().any(|event| matches!(
        event,
        RoderEvent::ContextCompactionSkipped(skipped)
            if skipped.reason == "prune_sufficient"
    )));
}

#[tokio::test]
async fn force_compact_uses_llm_snapshot_when_available() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let thread_root =
        std::env::temp_dir().join(format!("roder-force-compact-{}", uuid::Uuid::new_v4()));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            auto_compact_token_limit: Some(1),
            file_backed_dynamic_context: false,
            ..RuntimeConfig::default()
        },
    )
    .unwrap();
    let thread_id = runtime
        .create_thread(Some("Force compact".to_string()))
        .await
        .unwrap()
        .thread_id;
    runtime
        .persist_turn_item(
            &thread_id,
            &"turn-1".to_string(),
            &TranscriptItem::UserMessage(UserMessage::text("old".repeat(200))),
        )
        .await
        .unwrap();
    runtime
        .persist_turn_item(
            &thread_id,
            &"turn-1".to_string(),
            &TranscriptItem::UserMessage(UserMessage::text("current")),
        )
        .await
        .unwrap();
    let outcome = runtime
        .force_compact_thread(
            &thread_id,
            &"turn-1".to_string(),
            Some("keep current prompt".to_string()),
        )
        .await
        .unwrap();
    assert!(outcome.compacted);
    let _ = std::fs::remove_dir_all(thread_root);
}

#[tokio::test]
async fn repeat_compaction_within_turn_is_blocked_after_first_summary() {
    let items = vec![
        build_compaction_record("summary".to_string()),
        TranscriptItem::UserMessage(UserMessage::text("x".repeat(20_000))),
    ];
    let options = CompactionOptions {
        allow_repeat: false,
        ..CompactionOptions::default()
    };
    assert!(!should_compact_transcript(&items, None, Some(1), &options));
}

#[tokio::test]
async fn compaction_without_file_backed_context_keeps_legacy_summary_only() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-thread-artifacts-disabled-{}",
        uuid::Uuid::new_v4()
    ));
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
            custom_chat_providers: std::collections::HashMap::new(),
            file_backed_dynamic_context: false,
            model_context_window: None,
            model_auto_compact_token_limits: Default::default(),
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
            roadmap_data_dir: None,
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
            media_generation: Default::default(),
            review: Default::default(),
        },
    )
    .unwrap();
    let thread_id = runtime
        .create_thread(Some("Legacy compaction".to_string()))
        .await
        .unwrap()
        .thread_id;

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
                && !summary.summary.contains("read_artifact")
    ));
    assert!(
        runtime
            .context_artifacts()
            .list_artifacts(&thread_id)
            .unwrap()
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(thread_root);
}
