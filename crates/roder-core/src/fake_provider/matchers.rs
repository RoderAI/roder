use roder_api::inference::AgentInferenceRequest;
use roder_api::transcript::TranscriptItem;

pub(super) fn should_emit_review(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_REVIEW_FINDINGS")
}

pub(super) fn should_request_user_input(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_REQUEST_USER_INPUT")
        && !request.transcript.iter().any(|item| {
            matches!(
                item,
                TranscriptItem::ToolResult(result)
                    if result.name.as_deref() == Some("request_user_input")
            )
        })
}

pub(super) fn user_input_unavailable(request: &AgentInferenceRequest) -> bool {
    request.transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::ToolResult(result)
                if result.name.as_deref() == Some("request_user_input")
                    && result.is_error
                    && result.result.contains("User input is unavailable")
        )
    })
}

pub(super) fn should_call_external_tool(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_EXTERNAL_TOOL") && !has_tool_result(request, "acme_lookup")
}

pub(super) fn should_update_task_ledger(request: &AgentInferenceRequest) -> bool {
    (prompt_contains(request, "FAKE_TASK_LEDGER_UPDATE")
        || prompt_contains(request, "FAKE_TASK_LEDGER_COMPLETE"))
        && !request.transcript.iter().any(|item| {
            matches!(
                item,
                TranscriptItem::ToolResult(result)
                    if result.name.as_deref() == Some("task_ledger.update")
            )
        })
}

pub(super) fn should_write_file(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_WRITE_FILE")
        && !request.transcript.iter().any(|item| {
            matches!(
                item,
                TranscriptItem::ToolResult(result)
                    if result.name.as_deref() == Some("write_file")
            )
        })
}

pub(super) fn should_grep(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_GREP_INDEXED")
        && !request.transcript.iter().any(|item| {
            matches!(
                item,
                TranscriptItem::ToolResult(result) if result.name.as_deref() == Some("grep")
            )
        })
}

pub(super) fn should_zerolang_graph_dump(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_ZEROLANG_GRAPH_EDIT")
        && !has_tool_result(request, "zerolang_graph_dump")
}

pub(super) fn should_zerolang_edit(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_ZEROLANG_GRAPH_EDIT")
        && has_tool_result(request, "zerolang_graph_dump")
        && !has_tool_result(request, "zerolang_edit")
}

pub(super) fn should_discovery_search(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_DISCOVERY_SEARCH")
        && !request.transcript.iter().any(|item| {
            matches!(
                item,
                TranscriptItem::ToolResult(result)
                    if result.name.as_deref() == Some("discovery.search")
            )
        })
}

pub(super) fn should_discovery_read(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_DISCOVERY_PROMOTE")
        && request.transcript.iter().any(|item| {
            matches!(
                item,
                TranscriptItem::ToolResult(result)
                    if result.name.as_deref() == Some("discovery.search")
            )
        })
        && !request.transcript.iter().any(|item| {
            matches!(
                item,
                TranscriptItem::ToolResult(result)
                    if result.name.as_deref() == Some("discovery.read")
            )
        })
}

pub(super) fn should_spawn_fake_agent(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_AGENT_CONTROL_SMOKE") && !has_tool_result(request, "spawn_agent")
}

pub(super) fn should_list_fake_agents(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_AGENT_CONTROL_SMOKE")
        && has_tool_result(request, "spawn_agent")
        && !has_tool_result(request, "list_agents")
}

pub(super) fn should_message_fake_agent(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_AGENT_CONTROL_SMOKE")
        && has_tool_result(request, "list_agents")
        && !has_tool_result(request, "send_message")
}

pub(super) fn should_wait_fake_agent(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_AGENT_CONTROL_SMOKE")
        && has_tool_result(request, "send_message")
        && !has_tool_result(request, "wait_agent")
}

pub(super) fn should_close_fake_agent(request: &AgentInferenceRequest) -> bool {
    prompt_contains(request, "FAKE_AGENT_CONTROL_SMOKE")
        && has_tool_result(request, "wait_agent")
        && !has_tool_result(request, "close_agent")
}

pub(super) fn should_summarize_compaction(request: &AgentInferenceRequest) -> bool {
    request.metadata.get("roderCompactionSummary") == Some(&serde_json::json!(true))
        || prompt_contains(request, crate::compaction::COMPACTION_SUMMARY_PROMPT_MARKER)
}

pub(super) fn should_complete_verification(request: &AgentInferenceRequest) -> bool {
    request.transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::UserMessage(message)
                if message.text.contains("Verification gate blocked final completion")
        )
    }) && !request.transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::ToolResult(result)
                if result.name.as_deref() == Some("verification_review")
        )
    })
}

pub(super) fn verification_failed(request: &AgentInferenceRequest) -> bool {
    request.transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::ToolResult(result)
                if result.name.as_deref() == Some("verification_review")
                    && result.result.contains("Verification failed")
        )
    })
}

pub(super) fn has_tool_result(request: &AgentInferenceRequest, name: &str) -> bool {
    request.transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::ToolResult(result) if result.name.as_deref() == Some(name)
        )
    })
}

pub(super) fn prompt_contains(request: &AgentInferenceRequest, needle: &str) -> bool {
    request.transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::UserMessage(message) if message.text.contains(needle)
        )
    })
}

pub(super) fn task_ledger_arguments(complete: bool) -> String {
    let second_status = if complete { "completed" } else { "in_progress" };
    let mut second = serde_json::json!({
        "id": "verify",
        "content": "Verify task",
        "status": second_status
    });
    if complete {
        second["evidence"] = serde_json::json!("fake-provider");
    }
    serde_json::json!({
        "tasks": [
            { "id": "inspect", "content": "Inspect task", "status": "completed", "evidence": "fake-provider" },
            second
        ],
        "requireCompletionEvidence": true
    })
    .to_string()
}

pub(super) fn verification_arguments(failed: bool) -> String {
    let (status, open_gaps) = if failed {
        ("failed", serde_json::json!(["tests not run"]))
    } else {
        ("completed", serde_json::json!([]))
    };
    serde_json::json!({
        "originalTask": "fake verification eval",
        "changedFiles": ["src/lib.rs"],
        "toolEvidence": ["write_file wrote src/lib.rs"],
        "testsRun": if failed { serde_json::json!([]) } else { serde_json::json!(["cargo test -p roder-evals verification"]) },
        "openGaps": open_gaps,
        "status": status
    })
    .to_string()
}
