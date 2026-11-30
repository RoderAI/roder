use super::*;
use roder_api::automations::{
    AutomationCompleted, AutomationFailed, AutomationRunState, AutomationRunSummary,
    AutomationSkipped, AutomationStarted,
};
use roder_api::events::{
    InferenceEventReceived, InferenceRoutingDecisionEvent, TeamMemberCompleted, TeamMemberStarted,
    TeamStarted, TranscriptItemAppended, VerificationRequired,
};
use roder_api::inference::{InferenceEvent, ModelSelection, ReasoningDelta};
use roder_api::inference_routing::InferenceRoutingDecision;
use roder_api::notifications::NotificationKind;
use roder_api::teams::{
    AgentTeamDisplayMode, TeamMemberDescriptor, TeamMemberRole, TeamMemberStatus,
};
use roder_api::thread::{
    ThreadItem, ThreadItemDelta, ThreadItemEvent, ThreadItemEventKind, ThreadItemStatus,
};
use roder_api::transcript::{TranscriptItem, UserMessage};
use serde_json::json;

fn automation_run(state: AutomationRunState) -> AutomationRunSummary {
    AutomationRunSummary {
        run_id: "run-1".to_string(),
        automation_id: "automation-1".to_string(),
        occurrence_key: "automation-1:1770000000".to_string(),
        state,
        scheduled_for: OffsetDateTime::UNIX_EPOCH,
        queued_at: None,
        started_at: None,
        finished_at: None,
        thread_id: Some("thread-1".to_string()),
        turn_id: Some("turn-1".to_string()),
        task_id: Some("task-1".to_string()),
        server_id: Some("server-1".to_string()),
        server_role: Some("desktop".to_string()),
        exit_code: None,
        error: None,
        skip_reason: None,
    }
}

#[test]
fn recorded_tool_item_event_forwards_full_envelope() {
    let notifications = thread_item_event_notification(&ThreadItemEvent {
        seq: 7,
        event_id: "item-event-7".to_string(),
        thread_id: "thread-1".to_string(),
        turn_id: "turn-1".to_string(),
        timestamp: OffsetDateTime::UNIX_EPOCH,
        event: ThreadItemEventKind::ItemCompleted {
            item: ThreadItem::ToolExecution {
                id: "tool-1".to_string(),
                tool_call_id: "tool-1".to_string(),
                tool_name: "list_files".to_string(),
                status: ThreadItemStatus::Completed,
                input: Some(json!({ "path": ".", "shown": 3 })),
                output: Some("src\nCargo.toml".to_string()),
                error: None,
            },
        },
    })
    .into_iter()
    .collect::<Vec<_>>();

    assert_eq!(notifications.len(), 1);
    assert_eq!(notifications[0].method, "item/completed");
    assert_eq!(notifications[0].params["seq"], 7);
    assert_eq!(notifications[0].params["eventId"], "item-event-7");
    let item = &notifications[0].params["event"]["item"];
    assert_eq!(item["type"], "toolExecution");
    assert_eq!(item["toolName"], "list_files");
    assert_eq!(item["input"]["path"], ".");
    assert_eq!(item["input"]["shown"], 3);
    assert_eq!(item["output"], "src\nCargo.toml");
    assert!(item.get("payload").is_none());
}

#[test]
fn reasoning_delta_uses_dedicated_reasoning_text_notification() {
    let notifications = thread_item_event_notification(&ThreadItemEvent {
        seq: 1,
        event_id: "item-event-1".to_string(),
        thread_id: "thread-1".to_string(),
        turn_id: "turn-1".to_string(),
        timestamp: OffsetDateTime::UNIX_EPOCH,
        event: ThreadItemEventKind::ItemDelta {
            item_id: "turn-1-agent-reasoning".to_string(),
            delta: ThreadItemDelta::ReasoningText {
                delta: "Inspecting".to_string(),
                content_index: 0,
            },
        },
    })
    .into_iter()
    .collect::<Vec<_>>();

    assert_eq!(notifications.len(), 1);
    assert_eq!(notifications[0].method, "item/reasoning/textDelta");
    assert_eq!(
        notifications[0].params["event"]["itemId"],
        "turn-1-agent-reasoning"
    );
    assert_eq!(
        notifications[0].params["event"]["delta"]["delta"],
        "Inspecting"
    );
    assert_eq!(notifications[0].params["event"]["delta"]["contentIndex"], 0);
    assert!(
        notifications[0].params["event"]["delta"]
            .get("phase")
            .is_none()
    );
}

#[test]
fn inference_events_do_not_directly_emit_public_item_notifications() {
    let notifications = protocol_notifications_for_event(&RoderEvent::InferenceEventReceived(
        InferenceEventReceived {
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            event: InferenceEvent::ReasoningDelta(ReasoningDelta {
                text: "Inspecting".to_string(),
            }),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        },
    ));

    assert!(notifications.is_empty());
}

#[test]
fn inference_routing_decision_forwards_protocol_notification() {
    let selected = ModelSelection::roder("codex", "gpt-5.5");
    let notifications = protocol_notifications_for_event(&RoderEvent::InferenceRoutingDecision(
        InferenceRoutingDecisionEvent {
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            round_index: 1,
            default_selection: selected.clone(),
            selected_selection: selected,
            decision: InferenceRoutingDecision::selected(
                "local",
                ModelSelection::roder("codex", "gpt-5.5"),
                "risk floor signal",
            ),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        },
    ));

    assert_eq!(notifications.len(), 1);
    assert_eq!(notifications[0].method, "inference/routing/decision");
    assert_eq!(notifications[0].params["threadId"], "thread-1");
    assert_eq!(notifications[0].params["turnId"], "turn-1");
    assert_eq!(notifications[0].params["roundIndex"], 1);
    assert_eq!(notifications[0].params["decision"]["routerId"], "local");
}

#[test]
fn transcript_item_appended_does_not_emit_public_item_notification() {
    let notifications = protocol_notifications_for_event(&RoderEvent::TranscriptItemAppended(
        TranscriptItemAppended {
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            item_type: "user_message".to_string(),
            item_index: Some(0),
            item: Some(TranscriptItem::UserMessage(UserMessage::text("hello"))),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        },
    ));

    assert!(notifications.is_empty());
}

#[test]
fn team_member_completed_forwards_final_message_and_error() {
    let completed =
        protocol_notifications_for_event(&RoderEvent::TeamMemberCompleted(TeamMemberCompleted {
            team_id: "team-1".to_string(),
            member_id: "member-1".to_string(),
            member_thread_id: "thread-1".to_string(),
            turn_id: Some("turn-1".to_string()),
            status: TeamMemberStatus::Completed,
            final_message: Some("Review complete.".to_string()),
            error: None,
            timestamp: OffsetDateTime::UNIX_EPOCH,
        }));

    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].method, "team/member/completed");
    assert_eq!(completed[0].params["teamId"], "team-1");
    assert_eq!(completed[0].params["memberId"], "member-1");
    assert_eq!(completed[0].params["turnId"], "turn-1");
    assert_eq!(completed[0].params["status"], "completed");
    assert_eq!(completed[0].params["finalMessage"], "Review complete.");
    assert!(completed[0].params.get("error").is_none());

    let failed =
        protocol_notifications_for_event(&RoderEvent::TeamMemberCompleted(TeamMemberCompleted {
            team_id: "team-1".to_string(),
            member_id: "member-2".to_string(),
            member_thread_id: "thread-2".to_string(),
            turn_id: Some("turn-2".to_string()),
            status: TeamMemberStatus::Failed,
            final_message: None,
            error: Some("provider request failed".to_string()),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        }));
    assert_eq!(failed[0].params["error"], "provider request failed");
    assert!(failed[0].params.get("finalMessage").is_none());
}

#[test]
fn team_start_notifications_forward_complete_ultra_descriptors() {
    let member = TeamMemberDescriptor {
        id: "member-ultra".to_string(),
        role: TeamMemberRole::Teammate,
        name: "Reviewer".to_string(),
        task_name: Some("reviewer".to_string()),
        agent_path: Some("/root/reviewer".to_string()),
        thread_id: "thread-ultra".to_string(),
        parent_thread_id: Some("thread-root".to_string()),
        current_turn_id: Some("turn-ultra".to_string()),
        model_provider: Some("codex".to_string()),
        model: Some("gpt-5.6-terra".to_string()),
        policy_mode: roder_api::policy_mode::PolicyMode::Bypass,
        status: TeamMemberStatus::Running,
        final_message: None,
        terminal_error: None,
        pane_id: None,
    };
    let started = protocol_notifications_for_event(&RoderEvent::TeamStarted(TeamStarted {
        team_id: "team-ultra".to_string(),
        lead_thread_id: "thread-root".to_string(),
        display_mode: AgentTeamDisplayMode::InProcess,
        members: vec![member.clone()],
        tasks: Vec::new(),
        timestamp: OffsetDateTime::UNIX_EPOCH,
    }));
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].method, "team/started");
    assert_eq!(started[0].params["team"]["id"], "team-ultra");
    assert_eq!(
        started[0].params["team"]["members"][0]["model"],
        "gpt-5.6-terra"
    );
    assert_eq!(
        started[0].params["team"]["members"][0]["agentPath"],
        "/root/reviewer"
    );

    let member_started =
        protocol_notifications_for_event(&RoderEvent::TeamMemberStarted(TeamMemberStarted {
            team_id: "team-ultra".to_string(),
            member,
            timestamp: OffsetDateTime::UNIX_EPOCH,
        }));
    assert_eq!(member_started.len(), 1);
    assert_eq!(member_started[0].method, "team/member/started");
    let projected = &member_started[0].params["member"];
    assert_eq!(projected["taskName"], "reviewer");
    assert_eq!(projected["agentPath"], "/root/reviewer");
    assert_eq!(projected["parentThreadId"], "thread-root");
    assert_eq!(projected["currentTurnId"], "turn-ultra");
    assert_eq!(projected["modelProvider"], "codex");
    assert_eq!(projected["model"], "gpt-5.6-terra");
    assert_eq!(projected["policyMode"], "bypass");
    assert_eq!(projected["status"], "running");
}

#[test]
fn verification_required_notification_is_forwarded_to_protocol_clients() {
    let notifications =
        protocol_notifications_for_event(&RoderEvent::VerificationRequired(VerificationRequired {
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            reason: "code_changes_without_verification".to_string(),
            changed_files: vec!["src/lib.rs".to_string()],
            tool_evidence: vec!["write_file: wrote src/lib.rs".to_string()],
            tests_run: Vec::new(),
            open_gaps: Vec::new(),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        }));

    assert_eq!(notifications.len(), 1);
    assert_eq!(notifications[0].method, "verification/required");
    assert_eq!(notifications[0].params["threadId"], "thread-1");
    assert_eq!(notifications[0].params["changedFiles"][0], "src/lib.rs");
    assert_eq!(
        notifications[0].params["reason"],
        "code_changes_without_verification"
    );
}

#[test]
fn automations_notifications_cover_terminal_and_wait_states() {
    let started =
        protocol_notifications_for_event(&RoderEvent::AutomationStarted(AutomationStarted {
            run: automation_run(AutomationRunState::Running),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        }));
    assert_eq!(started[0].method, "automations/runStarted");
    assert_eq!(started[0].params["run"]["automationId"], "automation-1");
    assert_eq!(started[0].params["run"]["state"], "running");

    let completed =
        protocol_notifications_for_event(&RoderEvent::AutomationCompleted(AutomationCompleted {
            run: automation_run(AutomationRunState::Completed),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        }));
    assert_eq!(completed[0].method, "automations/runCompleted");

    let failed =
        protocol_notifications_for_event(&RoderEvent::AutomationFailed(AutomationFailed {
            run: automation_run(AutomationRunState::Failed),
            error: "provider returned 500".to_string(),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        }));
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].method, "automations/runFailed");
    assert_eq!(failed[0].params["error"], "provider returned 500");

    let needs_input =
        protocol_notifications_for_event(&RoderEvent::AutomationFailed(AutomationFailed {
            run: automation_run(AutomationRunState::Failed),
            error: "automation run blocked waiting for interactive input".to_string(),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        }));
    assert_eq!(needs_input.len(), 2);
    assert_eq!(needs_input[0].method, "automations/runFailed");
    assert_eq!(needs_input[1].method, "automations/needsInput");

    let skipped =
        protocol_notifications_for_event(&RoderEvent::AutomationSkipped(AutomationSkipped {
            run: automation_run(AutomationRunState::Skipped),
            reason: "missed run expired".to_string(),
            timestamp: OffsetDateTime::UNIX_EPOCH,
        }));
    assert_eq!(skipped[0].method, "automations/runSkipped");
    assert_eq!(skipped[0].params["reason"], "missed run expired");
}

#[test]
fn automations_notifications_map_to_runtime_sinks() {
    let notice = notification_for_event(&RoderEvent::AutomationFailed(AutomationFailed {
        run: automation_run(AutomationRunState::Failed),
        error: "automation run blocked waiting for interactive input".to_string(),
        timestamp: OffsetDateTime::UNIX_EPOCH,
    }))
    .expect("automation needs-input notification");

    assert_eq!(notice.kind, NotificationKind::NeedsInput);
    assert_eq!(notice.title, "Automation needs input");
    assert_eq!(notice.thread_id.as_deref(), Some("thread-1"));
    assert_eq!(notice.metadata["automation_id"], "automation-1");
    assert_eq!(notice.metadata["run_id"], "run-1");
}
