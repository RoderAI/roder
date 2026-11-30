use time::OffsetDateTime;

use super::*;
use crate::inference::{ReasoningConfig, RuntimeProfile};

fn envelope(thread_id: Option<&str>, turn_id: Option<&str>, kind: &str) -> EventEnvelope {
    EventEnvelope {
        event_id: "event-1".to_string(),
        seq: 1,
        timestamp: OffsetDateTime::UNIX_EPOCH,
        source: EventSource::Core,
        kind: kind.to_string(),
        thread_id: thread_id.map(str::to_string),
        turn_id: turn_id.map(str::to_string),
        event: RoderEvent::TurnStarted(TurnStarted {
            thread_id: thread_id.unwrap_or("thread-a").to_string(),
            turn_id: turn_id.unwrap_or("turn-a").to_string(),
            runtime_profile: RuntimeProfile::Interactive,
            timestamp: OffsetDateTime::UNIX_EPOCH,
        }),
    }
}

#[test]
fn event_filter_matches_thread_turn_source_and_kind() {
    let envelope = envelope(Some("thread-a"), Some("turn-a"), "turn.started");
    let filter = EventFilter::for_turn("thread-a", "turn-a")
        .with_source(EventSource::Core)
        .with_kind("turn.started");

    assert!(filter.matches(&envelope));
    assert!(envelope.matches_filter(&filter));
    assert!(!EventFilter::for_thread("thread-b").matches(&envelope));
    assert!(!EventFilter::for_turn("thread-a", "turn-b").matches(&envelope));
    assert!(
        !EventFilter::default()
            .with_source(EventSource::Provider)
            .matches(&envelope)
    );
    assert!(
        !EventFilter::default()
            .with_kind("turn.completed")
            .matches(&envelope)
    );
}

#[test]
fn empty_event_filter_matches_everything() {
    assert!(EventFilter::default().matches(&envelope(None, None, "runtime.started")));
}

#[test]
fn code_index_event_kind_and_scope_are_visible() {
    let event = RoderEvent::CodeIndexProofFilteredResultDropped(
        crate::code_index::CodeIndexProofFilteredResultDropped {
            context: crate::code_index::CodeIndexEventContext {
                workspace_root: std::path::PathBuf::from("/repo"),
                generation_id: Some("gen-1".to_string()),
                thread_id: Some("thread-1".to_string()),
                turn_id: Some("turn-1".to_string()),
            },
            drop: crate::code_index::ProofFilteredDrop {
                query_id: "query-1".to_string(),
                path_hash: "path-hash".to_string(),
                content_hash: "content-hash".to_string(),
                reason: "proof missing".to_string(),
            },
            timestamp: OffsetDateTime::UNIX_EPOCH,
        },
    );

    assert_eq!(event.kind(), "code_index.proof_filtered_result_dropped");
    assert_eq!(event.thread_id().map(String::as_str), Some("thread-1"));
    assert_eq!(event.turn_id().map(String::as_str), Some("turn-1"));
    assert_eq!(event.source(), EventSource::Core);
}

#[test]
fn workflow_event_kind_scope_and_agent_metadata_are_visible() {
    let agent = crate::dynamic_workflows::WorkflowAgentRun {
        agent_id: "agent-1".to_string(),
        phase_id: "phase-1".to_string(),
        description: "Review findings".to_string(),
        status: crate::dynamic_workflows::WorkflowAgentStatus::Completed,
        lane: Some(crate::subagents::SubagentLane::Reviewer),
        model: Some("mock-model".to_string()),
        thread_id: Some("child-thread".to_string()),
        turn_id: Some("child-turn".to_string()),
        usage: Some(crate::inference::TokenUsage::new(10, 5, 15)),
        exit_reason: None,
        error: None,
        started_at: Some(OffsetDateTime::UNIX_EPOCH),
        completed_at: Some(OffsetDateTime::UNIX_EPOCH),
    };
    let event = RoderEvent::WorkflowAgentCompleted(WorkflowAgentCompleted {
        run_id: "run-1".to_string(),
        thread_id: Some("thread-1".to_string()),
        turn_id: Some("turn-1".to_string()),
        agent,
        timestamp: OffsetDateTime::UNIX_EPOCH,
    });

    assert_eq!(event.kind(), "workflows/agentCompleted");
    assert_eq!(event.source(), EventSource::Core);
    assert_eq!(event.thread_id().map(String::as_str), Some("thread-1"));
    assert_eq!(event.turn_id().map(String::as_str), Some("turn-1"));
}

#[test]
fn event_timestamps_serialize_as_rfc3339_strings() {
    let value =
        serde_json::to_value(envelope(Some("thread-a"), Some("turn-a"), "turn.started")).unwrap();

    assert_eq!(value["timestamp"], "1970-01-01T00:00:00Z");
    assert_eq!(
        value["event"]["TurnStarted"]["timestamp"],
        "1970-01-01T00:00:00Z"
    );
}

#[test]
fn subagent_trace_event_uses_parent_turn_for_filtering() {
    let summary = crate::trace::SubagentTraceSummary {
        trace_id: "trace-1".to_string(),
        parent: crate::trace::ParentTurnRef {
            thread_id: "parent-thread".to_string(),
            turn_id: "parent-turn".to_string(),
        },
        child_thread_id: "child-thread".to_string(),
        child_turn_id: "child-turn".to_string(),
        title: "Inspect repository".to_string(),
        role: "explorer".to_string(),
        model: Some("test-model".to_string()),
        lane: None,
        status: crate::trace::SubagentTraceStatus::Running,
        elapsed_ms: 10,
        usage: None,
        destination: None,
        latest_activity: None,
        error_summary: None,
        exit_reason: None,
    };
    let event = RoderEvent::SubagentTraceCreated(SubagentTraceCreated {
        summary,
        timestamp: OffsetDateTime::UNIX_EPOCH,
    });

    assert_eq!(event.kind(), "turn/subagentTraceCreated");
    assert_eq!(event.source(), EventSource::Extension);
    assert_eq!(event.thread_id().map(String::as_str), Some("parent-thread"));
    assert_eq!(event.turn_id().map(String::as_str), Some("parent-turn"));
}

#[test]
fn inference_started_and_team_member_deserialize_legacy_records_with_defaults() {
    let inf: RoderEvent = serde_json::from_value(serde_json::json!({
        "InferenceStarted": {
            "thread_id": "thread-a",
            "turn_id": "turn-a",
            "engine_id": "mock",
            "timestamp": "1970-01-01T00:00:00Z"
        }
    }))
    .unwrap();
    match inf {
        RoderEvent::InferenceStarted(started) => {
            assert_eq!(started.model.provider, "");
            assert_eq!(started.model.model, "");
            assert_eq!(started.reasoning, ReasoningConfig::default());
        }
        other => panic!("expected inference started, got {other:?}"),
    }

    let team: RoderEvent = serde_json::from_value(serde_json::json!({
        "TeamMemberCompleted": {
            "team_id": "team-a",
            "member_id": "member-a",
            "member_thread_id": "thread-a",
            "turn_id": "turn-a",
            "status": "completed",
            "timestamp": "1970-01-01T00:00:00Z"
        }
    }))
    .unwrap();
    match team {
        RoderEvent::TeamMemberCompleted(completed) => {
            assert!(completed.final_message.is_none());
            assert!(completed.error.is_none());
        }
        other => panic!("expected team completion, got {other:?}"),
    }
}
