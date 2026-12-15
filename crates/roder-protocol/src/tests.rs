use roder_api::automations::CatchUpPolicy;
use roder_api::policy_mode::PolicyMode;
use roder_api::teams::TeamMemberStatus;
use time::OffsetDateTime;

use crate::*;

#[test]
fn protocol_turn_start_params_accept_input_shape_and_controls() {
    let params: TurnStartParams = serde_json::from_value(serde_json::json!({
        "threadId": "thread-1",
        "input": [
            { "type": "text", "text": "hello" },
            { "type": "image", "imageUrl": "data:image/png;base64,YWJj" }
        ],
        "modelProvider": "mock",
        "model": "gpt-5.5",
        "reasoning": "high",
        "policyMode": "bypass"
    }))
    .unwrap();

    assert_eq!(params.thread_id, "thread-1");
    assert_eq!(params.input[0].kind, "text");
    assert_eq!(params.input[0].text.as_deref(), Some("hello"));
    assert_eq!(params.input[1].kind, "image");
    assert_eq!(
        params.input[1].image_url.as_deref(),
        Some("data:image/png;base64,YWJj")
    );
    assert!(!params.task_ledger_required);
    assert_eq!(params.model_provider.as_deref(), Some("mock"));
    assert_eq!(params.model.as_deref(), Some("gpt-5.5"));
    assert_eq!(params.reasoning.as_deref(), Some("high"));
    assert_eq!(params.policy_mode, Some(PolicyMode::Bypass));

    let ledger: TurnStartParams = serde_json::from_value(serde_json::json!({
        "threadId": "thread-1",
        "taskLedgerRequired": true
    }))
    .unwrap();
    assert!(ledger.task_ledger_required);
}

#[test]
fn protocol_turn_start_params_skip_absent_optional_wire_fields() {
    let params: TurnStartParams = serde_json::from_value(serde_json::json!({
        "threadId": "thread-1",
        "developerContext": "Connected accounts: example-service.",
        "mcpAuthToken": "scoped-token"
    }))
    .unwrap();
    assert_eq!(
        params.developer_context.as_deref(),
        Some("Connected accounts: example-service.")
    );
    assert_eq!(params.mcp_auth_token.as_deref(), Some("scoped-token"));

    let encoded = serde_json::to_value(&params).unwrap();
    assert_eq!(
        encoded["developerContext"],
        "Connected accounts: example-service."
    );
    assert_eq!(encoded["mcpAuthToken"], "scoped-token");

    let without: TurnStartParams = serde_json::from_value(serde_json::json!({
        "threadId": "thread-1"
    }))
    .unwrap();
    let encoded_without = serde_json::to_value(&without).unwrap();
    assert!(without.developer_context.is_none());
    assert!(without.mcp_auth_token.is_none());
    assert!(encoded_without.get("developerContext").is_none());
    assert!(encoded_without.get("mcpAuthToken").is_none());
}

#[test]
fn protocol_thread_start_params_round_trip_runner_selection() {
    let params: ThreadStartParams = serde_json::from_value(serde_json::json!({
        "workspaceId": "ws-1",
        "model": null,
        "modelProvider": null,
        "reasoning": null,
        "runner": {
            "providerId": "acme",
            "config": { "space_id": "space-1", "mode": "readwrite" },
            "workspace": "/workspace"
        }
    }))
    .unwrap();

    let runner = params.runner.clone().expect("runner params");
    assert_eq!(runner.provider_id, "acme");
    assert_eq!(
        runner.config,
        Some(serde_json::json!({ "space_id": "space-1", "mode": "readwrite" }))
    );
    assert_eq!(runner.workspace, "/workspace");

    let encoded = serde_json::to_value(&params).unwrap();
    assert_eq!(encoded["runner"]["providerId"], "acme");
    assert_eq!(encoded["runner"]["workspace"], "/workspace");

    // Absent runner stays absent on the wire.
    let without: ThreadStartParams = serde_json::from_value(serde_json::json!({
        "workspaceId": "ws-1",
        "model": null,
        "modelProvider": null,
        "reasoning": null
    }))
    .unwrap();
    assert!(without.runner.is_none());
    assert!(
        serde_json::to_value(&without)
            .unwrap()
            .get("runner")
            .is_none()
    );
}

#[test]
fn thread_goal_set_params_preserve_null_budget_clear() {
    let params: ThreadGoalSetParams = serde_json::from_value(serde_json::json!({
        "threadId": "thread-a",
        "tokenBudget": null
    }))
    .unwrap();
    assert_eq!(params.thread_id, "thread-a");
    assert_eq!(params.token_budget, Some(None));

    let params: ThreadGoalSetParams = serde_json::from_value(serde_json::json!({
        "threadId": "thread-a"
    }))
    .unwrap();
    assert_eq!(params.token_budget, None);
}

#[test]
fn thread_status_serializes_required_activity_fields() {
    let idle = serde_json::to_value(ThreadStatus {
        kind: "idle".to_string(),
        active_turn_id: None,
        active_flags: Vec::new(),
    })
    .unwrap();
    assert_eq!(
        idle,
        serde_json::json!({
            "type": "idle",
            "activeTurnId": null,
            "activeFlags": []
        })
    );

    let running = serde_json::to_value(ThreadStatus {
        kind: "running".to_string(),
        active_turn_id: Some("turn-1".to_string()),
        active_flags: vec!["approvalRequired".to_string()],
    })
    .unwrap();
    assert_eq!(
        running,
        serde_json::json!({
            "type": "running",
            "activeTurnId": "turn-1",
            "activeFlags": ["approvalRequired"]
        })
    );
}

#[test]
fn protocol_notifications_serialize_tagged_item_deltas() {
    let agent_delta = JsonRpcNotification {
        jsonrpc: "2.0".to_string(),
        method: "item/agentMessage/delta".to_string(),
        params: serde_json::to_value(ThreadItemEvent {
            seq: 1,
            event_id: "event-1".to_string(),
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            timestamp: OffsetDateTime::UNIX_EPOCH,
            event: ThreadItemEventKind::ItemDelta {
                item_id: "turn-1-assistant".to_string(),
                delta: ThreadItemDelta::AgentMessageText {
                    delta: "hello".to_string(),
                    phase: Some("final_answer".to_string()),
                },
            },
        })
        .unwrap(),
    };

    let value = serde_json::to_value(agent_delta).unwrap();
    assert_eq!(value["jsonrpc"], "2.0");
    assert_eq!(value["method"], "item/agentMessage/delta");
    assert_eq!(value["params"]["event"]["type"], "itemDelta");
    assert_eq!(
        value["params"]["event"]["delta"]["type"],
        "agentMessageText"
    );
    assert_eq!(value["params"]["event"]["delta"]["phase"], "final_answer");

    let reasoning_delta = JsonRpcNotification {
        jsonrpc: "2.0".to_string(),
        method: "item/reasoning/textDelta".to_string(),
        params: serde_json::to_value(ThreadItemEvent {
            seq: 1,
            event_id: "event-1".to_string(),
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            timestamp: OffsetDateTime::UNIX_EPOCH,
            event: ThreadItemEventKind::ItemDelta {
                item_id: "turn-1-agent-reasoning".to_string(),
                delta: ThreadItemDelta::ReasoningText {
                    delta: "thinking".to_string(),
                    content_index: 0,
                },
            },
        })
        .unwrap(),
    };
    let value = serde_json::to_value(reasoning_delta).unwrap();
    assert_eq!(value["params"]["event"]["delta"]["contentIndex"], 0);
}

#[test]
fn thread_items_serialize_as_typed_public_items() {
    let reasoning = serde_json::to_value(Item::Reasoning {
        id: "turn-1-agent-reasoning".to_string(),
        summary: vec!["Inspecting project".to_string()],
        content: vec!["I need to inspect files.".to_string()],
        status: Some(ThreadItemStatus::Completed),
    })
    .unwrap();
    assert_eq!(
        reasoning,
        serde_json::json!({
            "type": "reasoning",
            "id": "turn-1-agent-reasoning",
            "summary": ["Inspecting project"],
            "content": ["I need to inspect files."],
            "status": "completed"
        })
    );

    let selected = roder_api::inference::ModelSelection::roder("anthropic", "claude-sonnet-5");
    let routing = serde_json::to_value(Item::RoutingDecision {
        id: "turn-1-routing-decision-0".to_string(),
        decision: InferenceRoutingDecisionEvent {
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            round_index: 0,
            default_selection: roder_api::inference::ModelSelection::roder("openai", "gpt-5.5"),
            selected_selection: selected.clone(),
            decision: roder_api::inference_routing::InferenceRoutingDecision::selected(
                "local",
                selected,
                "Large diff and failing tests",
            ),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        },
        status: Some(ThreadItemStatus::Completed),
    })
    .unwrap();
    assert_eq!(routing["type"], "routingDecision");
    assert_eq!(
        routing["decision"]["selectedSelection"]["model"],
        "claude-sonnet-5"
    );
    assert_eq!(routing["status"], "completed");
}

#[test]
fn team_member_completion_notification_carries_optional_result_details() {
    let value = serde_json::to_value(TeamMemberCompletedNotification {
        team_id: "team-1".to_string(),
        member_id: "member-1".to_string(),
        turn_id: Some("turn-1".to_string()),
        status: TeamMemberStatus::Completed,
        final_message: Some("Review complete: no blocking issues.".to_string()),
        error: None,
    })
    .unwrap();

    assert_eq!(
        value["finalMessage"],
        "Review complete: no blocking issues."
    );
    assert!(value.get("error").is_none());

    let legacy: TeamMemberCompletedNotification = serde_json::from_value(serde_json::json!({
        "teamId": "team-1",
        "memberId": "member-1",
        "turnId": null,
        "status": "failed"
    }))
    .unwrap();
    assert!(legacy.final_message.is_none());
    assert!(legacy.error.is_none());
    let encoded = serde_json::to_value(legacy).unwrap();
    assert!(encoded.get("finalMessage").is_none());
    assert!(encoded.get("error").is_none());
}

#[test]
fn automations_protocol_structs_deserialize_tagged_policies() {
    let create: AutomationsCreateParams = serde_json::from_value(serde_json::json!({
        "name": "Nightly cleanup",
        "project": { "cwd": "/repo", "displayName": "repo" },
        "schedule": { "interval": { "seconds": 300 } },
        "prompt": "summarize status",
        "modelProvider": "codex",
        "model": "gpt-5.5",
        "policyMode": "accept_all",
        "catchUp": { "runLatestOnly": null },
        "concurrency": "forbid"
    }))
    .unwrap();
    assert_eq!(create.policy_mode, Some(PolicyMode::AcceptAll));
    assert_eq!(create.catch_up, CatchUpPolicy::RunLatestOnly);

    let update = AutomationsUpdateParams {
        automation_id: "automation-1".to_string(),
        patch: AutomationsUpdatePatch {
            model_provider: Some("codex".to_string()),
            catch_up: Some(CatchUpPolicy::SkipExpired { grace_seconds: 60 }),
            ..AutomationsUpdatePatch::default()
        },
    };
    let value = serde_json::to_value(update).unwrap();
    assert_eq!(value["patch"]["catchUp"]["skipExpired"]["graceSeconds"], 60);
}

#[test]
fn media_image_generation_params_flatten_the_canonical_request() {
    let params: MediaImageGenerateParams = serde_json::from_value(serde_json::json!({
        "prompt": "a tiny test image",
        "provider": "openai",
        "model": "gpt-image-2",
        "count": 2,
        "size": "1024x1024",
        "threadId": "thread-1"
    }))
    .unwrap();
    assert_eq!(params.request.prompt, "a tiny test image");
    assert_eq!(params.request.provider.as_deref(), Some("openai"));
    assert_eq!(params.request.count, Some(2));
    assert_eq!(params.thread_id.as_deref(), Some("thread-1"));
}

#[test]
fn json_rpc_boundary_envelopes_round_trip() {
    let request = JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: Some(serde_json::json!(7)),
        method: "processes/list".to_string(),
        params: Some(serde_json::json!({"includeCompleted": true})),
    };
    let response = JsonRpcResponse {
        jsonrpc: "2.0".to_string(),
        id: Some(serde_json::json!(7)),
        result: Some(serde_json::json!({"processes": []})),
        error: None,
    };
    let notification = JsonRpcNotification {
        jsonrpc: "2.0".to_string(),
        method: "processes/changed".to_string(),
        params: serde_json::json!({"processId": "proc-a"}),
    };

    assert_eq!(
        serde_json::to_value(&request).unwrap()["method"],
        "processes/list"
    );
    assert_eq!(
        serde_json::to_value(&response).unwrap()["result"]["processes"],
        serde_json::json!([])
    );
    assert_eq!(
        serde_json::to_value(&notification).unwrap()["method"],
        "processes/changed"
    );
}

#[test]
fn protocol_backend_fields_default_to_roder_and_roundtrip_explicit_backends() {
    let init: InitializeResult = serde_json::from_value(serde_json::json!({
        "provider": "openai",
        "model": "gpt-6.1-sol",
        "cwd": "/repo"
    }))
    .unwrap();
    assert_eq!(init.backend, roder_api::BACKEND_RODER);
    assert_eq!(serde_json::to_value(&init).unwrap()["backend"], "roder");

    let model: Model = serde_json::from_value(serde_json::json!({
        "id": "claude-sonnet-4-5",
        "name": "Claude Sonnet 4.5",
        "backend": "pi",
        "modelProvider": "anthropic",
        "defaultReasoningEffort": "medium",
        "reasoningEfforts": ["low", "medium"],
        "isDefault": true
    }))
    .unwrap();
    assert_eq!(model.backend, "pi");

    let providers: ProvidersListResult = serde_json::from_value(serde_json::json!({
        "active_provider": "openai",
        "active_model": "gpt-6.2-astra",
        "active_reasoning": "low",
        "providers": []
    }))
    .unwrap();
    assert_eq!(providers.active_backend, roder_api::BACKEND_RODER);

    let select_params = ProviderSelectParams {
        backend: None,
        provider: "openai".to_string(),
        model: Some("gpt-6.2-astra".to_string()),
        reasoning: None,
        thread_id: None,
    };
    assert!(
        serde_json::to_value(&select_params)
            .unwrap()
            .get("backend")
            .is_none()
    );

    let select_result: ProviderSelectResult = serde_json::from_value(serde_json::json!({
        "provider": "openai",
        "model": "gpt-6.2-astra",
        "reasoning": "low"
    }))
    .unwrap();
    assert_eq!(select_result.backend, roder_api::BACKEND_RODER);

    let choice = ModelSelectChoice::Manual {
        backend: Some("codex".to_string()),
        provider: "openai".to_string(),
        model: Some("gpt-6.2-astra".to_string()),
        reasoning: None,
    };
    let encoded_choice = serde_json::to_value(&choice).unwrap();
    assert_eq!(encoded_choice["backend"], "codex");
    assert_eq!(
        serde_json::from_value::<ModelSelectChoice>(encoded_choice).unwrap(),
        choice
    );

    let model_select_result: ModelSelectResult = serde_json::from_value(serde_json::json!({
        "selectionMode": { "type": "manual", "provider": "openai", "model": "gpt-6.2-astra" },
        "provider": "openai",
        "model": "gpt-6.2-astra",
        "reasoning": "low"
    }))
    .unwrap();
    assert_eq!(model_select_result.backend, roder_api::BACKEND_RODER);

    let settings: SettingsGetResult = serde_json::from_value(serde_json::json!({
        "web_search": { "mode": "disabled" },
        "search_index": { "enabled": true },
        "shell": { "shell": "bash", "options": ["bash"] },
        "default_provider": "openai",
        "default_model": "gpt-6.1-sol",
        "default_reasoning": "medium",
        "default_mode": "default",
        "file_backed_dynamic_context": true
    }))
    .unwrap();
    assert_eq!(settings.default_backend, roder_api::BACKEND_RODER);
}
