#[path = "remote_runner/coding_tools_tests.rs"]
mod coding_tools_tests;
mod common;
#[path = "remote_runner/concurrency_tests.rs"]
mod concurrency_tests;
#[cfg(feature = "durable")]
#[path = "remote_runner/durable.rs"]
mod durable;
#[path = "remote_runner/lifecycle_tests.rs"]
mod lifecycle_tests;
#[path = "remote_runner/mock_runner.rs"]
mod mock_runner;
#[path = "remote_runner/scheduling.rs"]
mod scheduling;
#[path = "remote_runner/unload.rs"]
mod unload;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::stream;
use roder_api::catalog::PROVIDER_MOCK;
use roder_api::events::RoderEvent;
use roder_api::extension::{ExtensionRegistryBuilder, InferenceEngineId, ToolProviderId};
use roder_api::inference::*;
use roder_api::remote_runner::{
    RemoteRunnerProvider, RemoteRunnerProviderId, RemoteRunnerSession,
    RemoteWorkspaceExecutionLease, RunnerCapabilities, RunnerCommandId, RunnerCommandRequest,
    RunnerCommandResult, RunnerDestination, RunnerFileReadRequest, RunnerFileReadResult,
    RunnerFileWriteRequest, RunnerManifest, RunnerPortRequest, RunnerPortResult,
    RunnerSessionState, RunnerSnapshotRef, RunnerWorkspaceExecutionLeaseRequest,
};
use roder_api::thread::ThreadStore;
use roder_api::tools::{
    ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolRegistry, ToolResult,
    ToolSpec,
};
use roder_core::{Runtime, RuntimeConfig, StartTurnRequest, default_instructions};
use roder_ext_jsonl_thread_store::store::{JsonlThreadStore, JsonlThreadStoreFactory};
use roder_ext_runner_sprites::{
    LIVE_ENV as SPRITES_LIVE_ENV, PROVIDER_ID as SPRITES_PROVIDER_ID, SpritesRunnerProvider,
};
use roder_ext_runner_unix_local::UnixLocalRunnerProvider;
use time::OffsetDateTime;

use common::{temp_dir, turn_request};
use mock_runner::*;

fn tool_call_round(calls: &[(&str, &str, &str)]) -> Vec<InferenceEvent> {
    let mut events = calls
        .iter()
        .map(|(id, name, arguments)| {
            InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: id.to_string(),
                name: name.to_string(),
                arguments: arguments.to_string(),
            })
        })
        .collect::<Vec<_>>();
    events.push(InferenceEvent::Completed(CompletionMetadata {
        stop_reason: Some("tool_calls".to_string()),
        provider_response_id: Some("resp-tools".to_string()),
    }));
    events
}

fn final_round() -> Vec<InferenceEvent> {
    vec![
        InferenceEvent::MessageDelta(MessageDelta {
            text: "done".to_string(),
            phase: None,
        }),
        InferenceEvent::Completed(CompletionMetadata {
            stop_reason: Some("stop".to_string()),
            provider_response_id: Some("resp-final".to_string()),
        }),
    ]
}

fn coding_tools_runtime(
    session_dir: PathBuf,
    scratch: PathBuf,
    provider: MockRunnerProvider,
    rounds: Vec<Vec<InferenceEvent>>,
) -> Arc<Runtime> {
    coding_tools_runtime_with_deadline(session_dir, scratch, provider, rounds, None)
}

fn coding_tools_runtime_with_deadline(
    session_dir: PathBuf,
    scratch: PathBuf,
    provider: MockRunnerProvider,
    rounds: Vec<Vec<InferenceEvent>>,
    turn_deadline_seconds: Option<u64>,
) -> Arc<Runtime> {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(ScriptedEngine {
        rounds: Mutex::new(rounds),
    }));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: session_dir,
    }));
    builder.remote_runner_provider(Arc::new(provider));
    builder
        .tool_contributor(roder_tools::builtin_coding_tools_contributor(scratch.clone()).unwrap());
    Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                workspace: Some(scratch.display().to_string()),
                policy_mode: roder_api::policy_mode::PolicyMode::Bypass,
                runtime_profile: if turn_deadline_seconds.is_some() {
                    roder_api::inference::RuntimeProfile::NonInteractive
                } else {
                    roder_api::inference::RuntimeProfile::Interactive
                },
                turn_deadline_seconds,
                model_parallel_tool_calls: HashMap::from([(
                    roder_api::ModelRef::roder("mock", "mock"),
                    true,
                )]),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    )
}

#[derive(Debug, Clone)]
struct CompletedToolCall {
    tool_name: Option<String>,
    output: Option<String>,
    is_error: bool,
}

async fn run_turn_collecting_tool_calls(
    runtime: &Arc<Runtime>,
    thread_id: &str,
    workspace: &std::path::Path,
) -> Vec<CompletedToolCall> {
    let mut events = runtime.subscribe_events();
    let mut req = turn_request(thread_id, "run the scripted tools");
    req.workspace = workspace.display().to_string();
    runtime.start_turn(req).await.unwrap();
    let mut completed = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .unwrap()
            .unwrap();
        match event.event {
            RoderEvent::ToolCallCompleted(call) => completed.push(CompletedToolCall {
                tool_name: call.tool_name,
                output: call.output,
                is_error: call.is_error,
            }),
            RoderEvent::ExternalToolCallRequested(request) => {
                runtime
                    .resolve_external_tool_call(
                        &request.request_id,
                        roder_core::ExternalToolResolution {
                            output: "external MCP result".to_string(),
                            is_error: false,
                        },
                    )
                    .await
                    .unwrap();
            }
            RoderEvent::TurnCompleted(_) => break,
            RoderEvent::TurnFailed(failed) => panic!("turn failed: {}", failed.error),
            _ => {}
        }
    }
    completed
}

async fn runtime(session_dir: PathBuf, workspace: PathBuf) -> Arc<Runtime> {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FinalEngine {
        requests: Mutex::new(0),
    }));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: session_dir,
    }));
    builder.remote_runner_provider(Arc::new(UnixLocalRunnerProvider::default()));
    Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                workspace: Some(workspace.display().to_string()),
                remote_runner_destination: Some(RunnerDestination {
                    id: "unix-local".to_string(),
                    provider_id: "unix-local".to_string(),
                    config: serde_json::json!({ "root": workspace.display().to_string() }),
                    default_manifest: RunnerManifest::default(),
                }),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    )
}

fn runner_thread_request(
    workspace: &std::path::Path,
    provider_id: &str,
    config: serde_json::Value,
    runner_workspace: String,
) -> roder_core::CreateThreadRequest {
    roder_core::CreateThreadRequest {
        title: None,
        workspace: workspace.display().to_string(),
        workspace_id: None,
        root_id: None,
        provider: None,
        model: None,
        selection_mode: None,
        tool_allowlist: Vec::new(),
        service_tier: None,
        developer_instructions: None,
        external_tools: Vec::new(),
        runner: Some(roder_core::ThreadRunnerSelection {
            provider_id: provider_id.to_string(),
            config,
            workspace: runner_workspace,
            read_roots: Vec::new(),
        }),
    }
}

fn unix_runner_thread_request(workspace: &std::path::Path) -> roder_core::CreateThreadRequest {
    runner_thread_request(
        workspace,
        "unix-local",
        serde_json::json!({ "root": workspace.display().to_string() }),
        workspace.display().to_string(),
    )
}

fn mock_runner_thread_request(workspace: &std::path::Path) -> roder_core::CreateThreadRequest {
    runner_thread_request(
        workspace,
        "mock-hosted",
        serde_json::json!({}),
        "/sandbox/workspace".to_string(),
    )
}

async fn start_and_wait(
    runtime: &Arc<Runtime>,
    events: &mut roder_api::events::EventReceiver,
    thread_id: &str,
    message: &str,
) {
    runtime
        .start_turn(turn_request(thread_id, message))
        .await
        .unwrap();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        match event.event {
            RoderEvent::TurnCompleted(_) => break,
            RoderEvent::TurnFailed(failed) => panic!("turn failed: {}", failed.error),
            _ => {}
        }
    }
    tokio::time::sleep(Duration::from_millis(25)).await;
}
