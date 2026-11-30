mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::tools::{ToolCall, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec};
use roder_api::transcript::TranscriptItem;
use roder_core::{Runtime, RuntimeConfig};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;
use serde_json::json;
use tokio::sync::Notify;

use common::{
    CallbackEngine, NamedNoopTool, StaticToolContributor, build_runtime, completed_event,
    delta_event, final_text_round, mock_config, request_tool_names, temp_dir, tool_call_event,
    turn_request, wait_for_completed, wait_for_kind,
};

struct EchoTool {
    release: Option<Arc<Notify>>,
}

#[async_trait::async_trait]
impl ToolExecutor for EchoTool {
    fn execution_mode(&self) -> roder_api::tools::ToolExecutionMode {
        if self.release.is_some() {
            roder_api::tools::ToolExecutionMode::SharedRead
        } else {
            roder_api::tools::ToolExecutionMode::Exclusive
        }
    }

    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "echo".to_string(),
            description: "Echo text".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "text": { "type": "string" } },
                "required": ["text"]
            }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        if let Some(release) = &self.release {
            release.notified().await;
            return Ok(ToolResult {
                id: call.id,
                name: call.name,
                text: "from blocked tool".to_string(),
                data: json!({ "text": "from blocked tool" }),
                is_error: false,
            });
        }
        let text = call
            .arguments
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_string();
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text: text.clone(),
            data: json!({ "text": text }),
            is_error: false,
        })
    }
}

struct FailingTool;

#[async_trait::async_trait]
impl ToolExecutor for FailingTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "failing_tool".to_string(),
            description: "Always returns an execution error".to_string(),
            parameters: json!({ "type": "object" }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        _call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        anyhow::bail!("path does not exist: crates/roder-tui/src/main.rs")
    }
}

fn echo_contributor(release: Option<Arc<Notify>>) -> Arc<StaticToolContributor> {
    StaticToolContributor::new("test-echo", vec![Arc::new(EchoTool { release })])
}

fn edit_surface_contributor() -> Arc<StaticToolContributor> {
    StaticToolContributor::new(
        "test-edit-surface",
        [
            "apply_patch",
            "write_file",
            "edit",
            "multi_edit",
            "read_file",
        ]
        .into_iter()
        .map(|name| Arc::new(NamedNoopTool(name)) as Arc<dyn ToolExecutor>)
        .collect(),
    )
}

fn tool_loop_engine(tool_rounds: usize) -> Arc<CallbackEngine> {
    CallbackEngine::new(move |_ctx, _req, turn| {
        if turn <= tool_rounds {
            Ok(vec![
                tool_call_event(&format!("call_{turn}"), "echo", r#"{"text":"from tool"}"#),
                completed_event(Some("tool_calls"), Some("resp_1")),
            ])
        } else {
            Ok(final_text_round("final after tool", None, Some("resp_2")))
        }
    })
}

fn phase_preserving_engine() -> Arc<CallbackEngine> {
    CallbackEngine::new(|_ctx, _req, turn| {
        if turn == 1 {
            Ok(vec![
                delta_event("I will inspect first.", Some("commentary")),
                tool_call_event("call_1", "echo", r#"{"text":"from tool"}"#),
                completed_event(Some("tool_calls"), None),
            ])
        } else {
            Ok(final_text_round("Done.", Some("final_answer"), None))
        }
    })
}

#[tokio::test]
async fn run_turn_continues_after_tool_result() {
    let engine = tool_loop_engine(1);
    let mut cfg = mock_config("gpt-5.5");
    cfg.reasoning = Some("low".to_string());
    cfg.auto_compact_token_limit = Some(10_000);
    let runtime = build_runtime(engine.clone(), vec![echo_contributor(None)], cfg);
    let mut events = runtime.subscribe_events();

    runtime
        .start_turn(turn_request("thread_1", "echo please"))
        .await
        .unwrap();
    wait_for_completed(&mut events, "thread_1").await;

    let requests = engine.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].reasoning.level.as_deref(), Some("low"));
    assert!(
        requests[0]
            .instructions
            .system
            .as_deref()
            .is_some_and(|text| text.contains("You are Roder")
                && text.contains("send a brief preamble message"))
    );
    assert!(requests[1].transcript.iter().any(
        |item| matches!(item, TranscriptItem::ToolResult(result) if result.result == "from tool")
    ));
}

#[tokio::test]
async fn run_turn_executes_parallel_tool_call_batch_concurrently() {
    let engine = CallbackEngine::new(|_ctx, _req, turn| {
        if turn == 1 {
            Ok(vec![
                tool_call_event("call_1", "echo", r#"{"text":"one"}"#),
                tool_call_event("call_2", "echo", r#"{"text":"two"}"#),
                completed_event(Some("tool_calls"), Some("resp_tools")),
            ])
        } else {
            Ok(final_text_round("done", None, Some("resp_done")))
        }
    });
    let release = Arc::new(Notify::new());
    let mut cfg = mock_config("gpt-5.5");
    cfg.reasoning = Some("low".to_string());
    let runtime = build_runtime(
        engine.clone(),
        vec![echo_contributor(Some(release.clone()))],
        cfg,
    );
    let mut events = runtime.subscribe_events();

    runtime
        .start_turn(turn_request("thread_parallel", "run tools"))
        .await
        .unwrap();

    let started = tokio::time::timeout(Duration::from_millis(300), async {
        let mut started = Vec::new();
        while started.len() < 2 {
            let event = events.recv().await.unwrap();
            if let roder_api::events::RoderEvent::ToolCallStarted(tool) = event.event {
                started.push(tool.tool_id);
            }
        }
        started
    })
    .await
    .unwrap_or_else(|_| {
        release.notify_waiters();
        panic!("runtime did not start both tool calls before the first blocked");
    });
    assert_eq!(started, vec!["call_1".to_string(), "call_2".to_string()]);

    release.notify_waiters();
    wait_for_completed(&mut events, "thread_parallel").await;

    let requests = engine.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].runtime.parallel_tool_calls, Some(true));
    assert_eq!(
        requests[1]
            .transcript
            .iter()
            .filter(|item| matches!(item, TranscriptItem::ToolResult(_)))
            .count(),
        2
    );
}

#[tokio::test]
async fn provider_start_errors_are_emitted_for_the_active_thread() {
    let engine =
        CallbackEngine::new(|_ctx, _req, _turn| anyhow::bail!("input exceeds the context window"));
    let runtime = build_runtime(engine, Vec::new(), RuntimeConfig::default());
    let mut events = runtime.subscribe_events();

    runtime
        .start_turn(turn_request("thread_context_error", "short prompt"))
        .await
        .unwrap();

    loop {
        let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let roder_api::events::RoderEvent::TurnFailed(failed) = event.event {
            assert_eq!(failed.thread_id, "thread_context_error");
            assert!(failed.error.contains("context window"));
            break;
        }
    }
}

#[tokio::test]
async fn context_limit_stream_start_errors_auto_compact_and_retry() {
    let attempts = Arc::new(Mutex::new(0usize));
    let attempts_for_cb = attempts.clone();
    let engine = CallbackEngine::new(move |_ctx, req, _turn| {
        if req
            .metadata
            .get("roderCompactionSummary")
            .and_then(|v| v.as_bool())
            == Some(true)
        {
            return Ok(final_text_round(
                "<state_snapshot>\ngoal: recover\nconstraints: none\nprogress: compacted\ndecisions: none\nfiles_and_artifacts: none\nopen_questions: none\nnext_steps: continue\n</state_snapshot>",
                Some("final_answer"),
                None,
            ));
        }
        let mut count = attempts_for_cb.lock().unwrap();
        *count += 1;
        if *count == 1 {
            anyhow::bail!(
                "xAI Responses error: OpenAI Responses error 400 Bad Request: This model's maximum prompt length is 500000 but the request contains 501133 tokens."
            );
        }
        Ok(final_text_round(
            "recovered after compact",
            Some("final_answer"),
            Some("resp_context_recovered"),
        ))
    });
    let runtime = build_runtime(engine.clone(), Vec::new(), mock_config("gpt-5.5"));
    let mut events = runtime.subscribe_events();

    runtime
        .start_turn(turn_request(
            "thread_context_limit_recovery",
            "continue after overflow",
        ))
        .await
        .unwrap();

    let mut saw_retry = false;
    loop {
        let event = tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .unwrap()
            .unwrap();
        match event.event {
            roder_api::events::RoderEvent::ReliabilityRetryRecorded(retry)
                if retry.details.message.contains("context_limit_recovery") =>
            {
                saw_retry = true;
            }
            roder_api::events::RoderEvent::TurnCompleted(done)
                if done.thread_id == "thread_context_limit_recovery" =>
            {
                break;
            }
            roder_api::events::RoderEvent::TurnFailed(failed)
                if failed.thread_id == "thread_context_limit_recovery" =>
            {
                panic!("turn failed instead of recovering: {}", failed.error);
            }
            _ => {}
        }
    }
    assert!(saw_retry);
    let non_summary: Vec<_> = engine
        .recorded_requests()
        .into_iter()
        .filter(|r| r.metadata.get("roderCompactionSummary") != Some(&json!(true)))
        .collect();
    assert!(non_summary.len() >= 2);
    assert!(non_summary[1].transcript.iter().any(|item| matches!(
        item,
        TranscriptItem::ContextCompaction(_) | TranscriptItem::Error(_)
    )));
}

#[tokio::test]
async fn commentary_phase_messages_and_service_tier_propagate_across_rounds() {
    let engine = phase_preserving_engine();
    let runtime = build_runtime(
        engine.clone(),
        vec![echo_contributor(None)],
        mock_config("mock"),
    );
    let mut events = runtime.subscribe_events();

    let mut req = turn_request("thread_phase_tier", "inspect");
    req.service_tier_override = Some("priority".to_string());
    runtime.start_turn(req).await.unwrap();
    wait_for_completed(&mut events, "thread_phase_tier").await;

    let requests = engine.recorded_requests();
    assert_eq!(requests.len(), 2);
    for request in &requests {
        assert_eq!(request.runtime.service_tier.as_deref(), Some("priority"));
    }
    assert!(requests[1].transcript.iter().any(|item| matches!(
        item,
        TranscriptItem::AssistantMessage(message)
            if message.text == "I will inspect first."
                && message.phase.as_deref() == Some("commentary")
    )));
}

#[tokio::test]
async fn steer_turn_is_included_in_next_provider_request() {
    let engine = tool_loop_engine(1);
    let release_tool = Arc::new(Notify::new());
    let runtime = build_runtime(
        engine.clone(),
        vec![echo_contributor(Some(release_tool.clone()))],
        RuntimeConfig::default(),
    );
    let mut events = runtime.subscribe_events();

    let turn_id = runtime
        .start_turn(turn_request("thread_steer", "start"))
        .await
        .unwrap();
    wait_for_kind(&mut events, "thread_steer", "tool.call_requested").await;

    runtime
        .steer_turn(
            "thread_steer".to_string(),
            turn_id,
            "use the new constraint".to_string(),
            Vec::new(),
        )
        .await
        .unwrap();
    release_tool.notify_one();
    wait_for_completed(&mut events, "thread_steer").await;

    let requests = engine.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].transcript.iter().any(|item| matches!(
        item,
        TranscriptItem::UserMessage(message) if message.text == "use the new constraint"
    )));
}

#[tokio::test]
async fn edit_tool_advertisement_follows_model_profile_and_overrides() {
    // Default patch-only model advertises apply_patch without edit/write_file/multi_edit.
    let engine = CallbackEngine::for_provider(roder_api::catalog::PROVIDER_OPENAI, |_, _, _| {
        Ok(final_text_round("done", None, None))
    });
    let runtime = build_runtime(
        engine.clone(),
        vec![edit_surface_contributor()],
        RuntimeConfig {
            default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
            default_model: "gpt-5.5".to_string(),
            ..RuntimeConfig::default()
        },
    );
    let mut events = runtime.subscribe_events();
    runtime
        .start_turn(turn_request("thread_patch_tools", "patch please"))
        .await
        .unwrap();
    wait_for_completed(&mut events, "thread_patch_tools").await;
    let names = request_tool_names(&engine.recorded_requests()[0]);
    assert!(names.contains(&"apply_patch".to_string()));
    assert!(names.contains(&"read_file".to_string()));
    for excluded in ["write_file", "edit", "multi_edit"] {
        assert!(!names.contains(&excluded.to_string()), "{names:?}");
    }

    // Edit-profile model retains apply_patch alongside edit/write_file/multi_edit.
    let engine = tool_loop_engine(0);
    let mut cfg = mock_config("edit-model");
    cfg.model_edit_tools = HashMap::from([(
        roder_api::ModelRef::roder(&cfg.default_provider, "edit-model"),
        "edit".to_string(),
    )]);
    let runtime = build_runtime(engine.clone(), vec![edit_surface_contributor()], cfg);
    let mut events = runtime.subscribe_events();
    runtime
        .start_turn(turn_request("thread_edit_tools", "edit please"))
        .await
        .unwrap();
    wait_for_completed(&mut events, "thread_edit_tools").await;
    let names = request_tool_names(&engine.recorded_requests()[0]);
    for included in [
        "apply_patch",
        "write_file",
        "edit",
        "multi_edit",
        "read_file",
    ] {
        assert!(names.contains(&included.to_string()), "{names:?}");
    }

    // Custom patch override filters runtime.tool_specs() directly.
    let mut cfg = mock_config("custom-model");
    cfg.model_edit_tools = HashMap::from([(
        roder_api::ModelRef::roder(&cfg.default_provider, "custom-model"),
        "patch".to_string(),
    )]);
    let runtime = build_runtime(tool_loop_engine(0), vec![edit_surface_contributor()], cfg);
    let names: Vec<_> = runtime
        .tool_specs()
        .await
        .into_iter()
        .map(|t| t.name)
        .collect();
    assert!(names.contains(&"apply_patch".to_string()));
    for excluded in ["edit", "multi_edit", "write_file"] {
        assert!(!names.contains(&excluded.to_string()), "{names:?}");
    }
}

#[tokio::test]
async fn model_can_spawn_long_lived_subagent_with_agent_control_tool() {
    let parent_thread_id_slot = Arc::new(Mutex::new(None::<String>));
    let thread_ids = Arc::new(Mutex::new(Vec::<String>::new()));
    let tool_names_by_thread = Arc::new(Mutex::new(Vec::<(String, Vec<String>)>::new()));
    let parent_saw_child_result = Arc::new(Mutex::new(false));
    let child_saw_queued_message = Arc::new(Mutex::new(false));

    let (p_slot, t_ids, tn_by_t, p_saw, c_saw) = (
        parent_thread_id_slot.clone(),
        thread_ids.clone(),
        tool_names_by_thread.clone(),
        parent_saw_child_result.clone(),
        child_saw_queued_message.clone(),
    );
    let engine = CallbackEngine::new(move |ctx, req, _turn| {
        let is_parent = p_slot.lock().unwrap().as_deref() == Some(ctx.thread_id);
        if is_parent
            && req.transcript.iter().any(|item| {
                matches!(item, TranscriptItem::UserMessage(m) if m.text.contains("child done"))
            })
        {
            *p_saw.lock().unwrap() = true;
        }
        if !is_parent
            && req.transcript.iter().any(|item| {
                matches!(
                    item,
                    TranscriptItem::UserMessage(m)
                        if m.text.contains("add one more detail")
                            && m.text.contains("turn this into a final review")
                )
            })
        {
            *c_saw.lock().unwrap() = true;
        }
        let has_result = |name: &str| {
            req.transcript.iter().any(|item| {
                matches!(item, TranscriptItem::ToolResult(r) if r.name.as_deref() == Some(name))
            })
        };
        t_ids.lock().unwrap().push(ctx.thread_id.to_string());
        tn_by_t.lock().unwrap().push((
            ctx.thread_id.to_string(),
            req.tools.iter().map(|t| t.name.clone()).collect(),
        ));
        let events = if is_parent && !has_result("spawn_agent") {
            vec![
                tool_call_event(
                    "call_spawn",
                    "spawn_agent",
                    &json!({"task_name": " Review-Code ", "message": "review the code"})
                        .to_string(),
                ),
                completed_event(Some("tool_calls"), Some("resp_spawn")),
            ]
        } else if is_parent && !has_result("list_agents") {
            vec![
                tool_call_event("call_list", "list_agents", "{}"),
                completed_event(Some("tool_calls"), Some("resp_list")),
            ]
        } else if is_parent && !has_result("send_message") {
            vec![
                tool_call_event(
                    "call_send",
                    "send_message",
                    &json!({"target": "/root/review_code", "message": "add one more detail"})
                        .to_string(),
                ),
                completed_event(Some("tool_calls"), Some("resp_send")),
            ]
        } else if is_parent && !has_result("followup_task") {
            vec![
                tool_call_event(
                    "call_followup",
                    "followup_task",
                    &json!({"target": "review_code", "message": "turn this into a final review"})
                        .to_string(),
                ),
                completed_event(Some("tool_calls"), Some("resp_followup")),
            ]
        } else if is_parent && !has_result("wait_agent") {
            vec![
                tool_call_event(
                    "call_wait",
                    "wait_agent",
                    &json!({"target": "review_code", "timeout_ms": 10_000}).to_string(),
                ),
                tool_call_event(
                    "call_interrupt",
                    "interrupt_agent",
                    &json!({"target": "review_code"}).to_string(),
                ),
                completed_event(Some("tool_calls"), Some("resp_followup_batch")),
            ]
        } else if is_parent {
            final_text_round("parent done", None, Some("resp_parent"))
        } else {
            final_text_round("child done", None, Some("resp_child"))
        };
        Ok(events)
    });

    let thread_root = temp_dir("agent-control-threads");
    let team_root = temp_dir("agent-control-teams");
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                policy_mode: roder_api::policy_mode::PolicyMode::Bypass,
                team_data_dir: Some(team_root.clone()),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let parent_thread_id = runtime
        .create_thread(Some("Agent control parent".to_string()))
        .await
        .unwrap()
        .thread_id;
    *parent_thread_id_slot.lock().unwrap() = Some(parent_thread_id.clone());
    let mut rx = runtime.subscribe_events();
    runtime
        .start_turn(turn_request(&parent_thread_id, "delegate this"))
        .await
        .unwrap();

    let mut saw_legacy_one_shot_completion = false;
    let mut saw_canonical_spawn_path = false;
    loop {
        let envelope = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .unwrap()
            .unwrap();
        if matches!(
            envelope.event,
            roder_api::events::RoderEvent::SubagentCompleted(_)
        ) {
            saw_legacy_one_shot_completion = true;
        }
        if let roder_api::events::RoderEvent::ToolCallCompleted(result) = &envelope.event
            && result.tool_name.as_deref() == Some("spawn_agent")
        {
            assert!(!result.is_error, "{:?}", result.output);
            saw_canonical_spawn_path = result
                .output
                .as_deref()
                .is_some_and(|output| output.contains("/root/review_code"));
        }
        if envelope.kind == "turn.completed"
            && envelope.thread_id.as_deref() == Some(parent_thread_id.as_str())
        {
            break;
        }
    }
    assert!(!saw_legacy_one_shot_completion);
    assert!(saw_canonical_spawn_path);

    let teams = runtime.list_teams().await;
    assert_eq!(teams.len(), 1);
    assert_eq!(teams[0].members.len(), 2);
    assert_eq!(
        teams[0].members[1].agent_path.as_deref(),
        Some("/root/review_code")
    );
    assert_eq!(
        teams[0].members[1].status,
        roder_api::teams::TeamMemberStatus::Completed
    );
    for text in ["add one more detail", "turn this into a final review"] {
        assert!(
            teams[0]
                .mailbox
                .iter()
                .any(|m| m.text == text && m.delivered)
        );
    }
    let recorded_threads = thread_ids.lock().unwrap().clone();
    assert_eq!(
        recorded_threads
            .iter()
            .filter(|id| *id == &teams[0].members[1].thread_id)
            .count(),
        2
    );
    let tools_by_thread = tool_names_by_thread.lock().unwrap().clone();
    for expected in [
        "spawn_agent",
        "send_message",
        "list_agents",
        "wait_agent",
        "interrupt_agent",
    ] {
        assert!(
            tools_by_thread
                .iter()
                .find(|(id, _)| id == &teams[0].lead_thread_id)
                .unwrap()
                .1
                .contains(&expected.to_string())
        );
        assert!(
            tools_by_thread
                .iter()
                .find(|(id, _)| id != &teams[0].lead_thread_id)
                .unwrap()
                .1
                .contains(&expected.to_string())
        );
    }
    assert!(*parent_saw_child_result.lock().unwrap());
    assert!(*child_saw_queued_message.lock().unwrap());

    let _ = std::fs::remove_dir_all(thread_root);
    let _ = std::fs::remove_dir_all(team_root);
}

#[tokio::test]
async fn tool_execution_errors_are_returned_to_model() {
    let engine = CallbackEngine::new(|_ctx, req, _turn| {
        let has_error = req.transcript.iter().any(|item| {
            matches!(
                item,
                TranscriptItem::ToolResult(r)
                    if r.is_error && r.result.contains("path does not exist")
            )
        });
        if has_error {
            Ok(final_text_round("recovered", None, Some("resp_recovered")))
        } else {
            Ok(vec![
                tool_call_event("call_failed_read", "failing_tool", "{}"),
                completed_event(Some("tool_calls"), Some("resp_tool")),
            ])
        }
    });
    let contributor = StaticToolContributor::new("test-failing", vec![Arc::new(FailingTool)]);
    let runtime = build_runtime(engine.clone(), vec![contributor], mock_config("mock"));
    let mut events = runtime.subscribe_events();

    runtime
        .start_turn(turn_request("thread_tool_error", "read missing file"))
        .await
        .unwrap();
    wait_for_completed(&mut events, "thread_tool_error").await;

    let requests = engine.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].transcript.iter().any(|item| matches!(
        item,
        TranscriptItem::ToolResult(result)
            if result.name.as_deref() == Some("failing_tool")
                && result.is_error
                && result.result == "path does not exist: crates/roder-tui/src/main.rs"
    )));
}

#[tokio::test]
async fn run_turn_allows_more_than_eight_tool_rounds() {
    let engine = tool_loop_engine(9);
    let mut cfg = mock_config("mock");
    cfg.reasoning = Some("low".to_string());
    cfg.auto_compact_token_limit = Some(10_000);
    let runtime = build_runtime(engine.clone(), vec![echo_contributor(None)], cfg);
    let mut events = runtime.subscribe_events();

    runtime
        .start_turn(turn_request("thread_many_tools", "keep using tools"))
        .await
        .unwrap();
    wait_for_completed(&mut events, "thread_many_tools").await;

    assert_eq!(engine.recorded_requests().len(), 10);
}

#[tokio::test]
async fn unknown_tool_completion_is_marked_as_error() {
    let engine = tool_loop_engine(1);
    let runtime = build_runtime(engine, Vec::new(), mock_config("mock"));
    let mut events = runtime.subscribe_events();

    runtime
        .start_turn(turn_request("thread_unknown_tool", "echo please"))
        .await
        .unwrap();

    loop {
        let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if let roder_api::events::RoderEvent::ToolCallCompleted(completed) = event.event {
            assert!(completed.is_error);
            break;
        }
    }
}

#[test]
fn duplicate_tool_contributors_fail_with_contributor_context() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(tool_loop_engine(1));
    builder.tool_contributor(StaticToolContributor::new(
        "search-a",
        vec![Arc::new(NamedNoopTool("web_search"))],
    ));
    builder.tool_contributor(StaticToolContributor::new(
        "search-b",
        vec![Arc::new(NamedNoopTool("web_search"))],
    ));

    let err = match builder.build() {
        Ok(_) => panic!("duplicate web_search tools should fail registry construction"),
        Err(err) => err,
    };
    let message = format!("{err:#}");
    assert!(
        message.contains("tool \"web_search\" is already registered"),
        "{message}"
    );
}
