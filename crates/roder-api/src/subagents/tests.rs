use crate::events::{ThreadId, TurnId};
use crate::extension::SubagentDispatcherId;
use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;

struct NoopDispatcher;

#[async_trait::async_trait]
impl SubagentDispatcher for NoopDispatcher {
    fn id(&self) -> SubagentDispatcherId {
        "noop".to_string()
    }

    fn definitions(&self) -> Vec<SubagentDefinition> {
        vec![SubagentDefinition {
            agent_type: "explore".to_string(),
            description: "Explore the workspace".to_string(),
            tools: vec!["Read".to_string()],
            model: Some("test-model".to_string()),
            system_prompt: Some("Report findings only".to_string()),
            permission_mode: SubagentPermissionMode::ReadOnly,
            max_turns: Some(4),
            max_result_chars: Some(4000),
        }]
    }

    async fn dispatch(
        &self,
        _parent_thread_id: ThreadId,
        _parent_turn_id: TurnId,
        request: SubagentRequest,
    ) -> anyhow::Result<SubagentResult> {
        Ok(SubagentResult {
            thread_id: "child-thread".to_string(),
            turn_id: "child-turn".to_string(),
            agent_type: request
                .subagent_type
                .unwrap_or_else(|| "explore".to_string()),
            model: request.model,
            final_message: "done".to_string(),
            usage: None,
            exit_reason: SubagentExitReason::Completed,
            transcript: None,
            metadata: serde_json::json!({}),
        })
    }
}

#[tokio::test]
async fn subagent_dispatcher_trait_is_object_safe() {
    let dispatcher: Arc<dyn SubagentDispatcher> = Arc::new(NoopDispatcher);

    assert_eq!(dispatcher.id(), "noop");
    assert_eq!(dispatcher.definitions()[0].agent_type, "explore");

    let result = dispatcher
        .dispatch(
            "parent-thread".to_string(),
            "parent-turn".to_string(),
            SubagentRequest {
                description: "Check files".to_string(),
                prompt: "Find the API entrypoint".to_string(),
                subagent_type: Some("explore".to_string()),
                model: Some("test-model".to_string()),
                provider: None,
                tools: Some(vec!["Read".to_string()]),
                lane: None,
                max_concurrent: None,
                allowed_tools: None,
                parent_deadline_seconds: None,
                inputs: None,
                timeout_seconds: Some(10),
            },
        )
        .await
        .unwrap();

    assert_eq!(result.thread_id, "child-thread");
    assert_eq!(result.exit_reason, SubagentExitReason::Completed);
}

fn swarm_request(items: &[&str]) -> AgentSwarmRequest {
    AgentSwarmRequest {
        description: "inspect files".to_string(),
        subagent_type: Some("explore".to_string()),
        prompt_template: Some("Read {{item}} and report.".to_string()),
        items: items.iter().map(|item| item.to_string()).collect(),
        resume_agent_ids: BTreeMap::new(),
    }
}

#[test]
fn agent_swarm_config_clamps_into_bounds() {
    let clamped = AgentSwarmConfig {
        max_subagents: 9001,
        initial_launch_limit: 0,
        launch_interval_ms: 700,
        max_concurrency: Some(0),
        child_timeout_seconds: Some(0),
        rate_limit_max_retries: 9001,
        ..AgentSwarmConfig::default()
    }
    .clamped();
    assert_eq!(clamped.max_subagents, AGENT_SWARM_MAX_SUBAGENTS);
    assert_eq!(clamped.initial_launch_limit, 1);
    assert_eq!(clamped.max_concurrency, Some(1));
    assert_eq!(clamped.child_timeout_seconds, Some(1));
    assert_eq!(
        clamped.rate_limit_max_retries,
        AGENT_SWARM_RATE_LIMIT_MAX_RETRIES_CAP
    );
}

#[test]
fn build_specs_expands_items_in_order() {
    let specs = build_agent_swarm_specs(
        &swarm_request(&["a.rs", "b.rs"]),
        &AgentSwarmConfig::default(),
    )
    .unwrap();
    assert_eq!(specs.len(), 2);
    assert_eq!(specs[0].index, 1);
    assert_eq!(specs[0].kind, AgentSwarmChildKind::Spawn);
    assert_eq!(specs[0].prompt, "Read a.rs and report.");
    assert_eq!(specs[1].prompt, "Read b.rs and report.");
}

#[test]
fn build_specs_orders_resumes_before_spawns() {
    let mut request = swarm_request(&["a.rs"]);
    request
        .resume_agent_ids
        .insert("agent-9".to_string(), "continue".to_string());
    let specs = build_agent_swarm_specs(&request, &AgentSwarmConfig::default()).unwrap();
    assert_eq!(specs.len(), 2);
    assert_eq!(specs[0].kind, AgentSwarmChildKind::Resume);
    assert_eq!(specs[0].resume_agent_id.as_deref(), Some("agent-9"));
    assert_eq!(specs[1].kind, AgentSwarmChildKind::Spawn);
    assert_eq!(specs[1].index, 2);
}

#[test]
fn build_specs_rejects_single_item_without_resume() {
    let err = build_agent_swarm_specs(&swarm_request(&["only.rs"]), &AgentSwarmConfig::default())
        .unwrap_err();
    assert_eq!(err, AgentSwarmValidationError::TooFewItems);
}

#[test]
fn build_specs_rejects_missing_placeholder() {
    let mut request = swarm_request(&["a.rs", "b.rs"]);
    request.prompt_template = Some("no placeholder here".to_string());
    let err = build_agent_swarm_specs(&request, &AgentSwarmConfig::default()).unwrap_err();
    assert_eq!(err, AgentSwarmValidationError::MissingPlaceholder);
}

#[test]
fn build_specs_rejects_duplicate_prompts() {
    let request = swarm_request(&["dup", "dup"]);
    let err = build_agent_swarm_specs(&request, &AgentSwarmConfig::default()).unwrap_err();
    assert!(matches!(
        err,
        AgentSwarmValidationError::DuplicatePrompt { .. }
    ));
}

#[test]
fn build_specs_enforces_max_subagents() {
    let config = AgentSwarmConfig {
        max_subagents: 2,
        ..AgentSwarmConfig::default()
    };
    let err = build_agent_swarm_specs(&swarm_request(&["a", "b", "c"]), &config).unwrap_err();
    assert_eq!(
        err,
        AgentSwarmValidationError::TooManySubagents { total: 3, max: 2 }
    );
}

#[test]
fn agent_swarm_result_renders_summary_and_resume_hint() {
    let result = AgentSwarmResult::from_children(vec![
        AgentSwarmChildResult {
            index: 1,
            kind: AgentSwarmChildKind::Spawn,
            item: Some("a.rs".to_string()),
            agent_id: Some("agent-1".to_string()),
            outcome: AgentSwarmChildOutcome::Completed,
            state: None,
            body: "ok".to_string(),
            usage: None,
        },
        AgentSwarmChildResult {
            index: 2,
            kind: AgentSwarmChildKind::Spawn,
            item: Some("b & c.rs".to_string()),
            agent_id: Some("agent-2".to_string()),
            outcome: AgentSwarmChildOutcome::Failed,
            state: Some(AgentSwarmChildState::Started),
            body: "boom <fatal>".to_string(),
            usage: None,
        },
    ]);
    assert_eq!(result.completed, 1);
    assert_eq!(result.failed, 1);
    assert!(result.needs_resume_hint());
    let text = result.render_text();
    assert!(text.contains("<summary>completed: 1, failed: 1</summary>"));
    assert!(text.contains("<resume_hint>"));
    assert!(text.contains("item=\"b &amp; c.rs\""));
    assert!(text.contains("boom &lt;fatal&gt;"));
    assert!(text.contains("outcome=\"failed\""));
}

#[test]
fn agent_swarm_dtos_round_trip_json() {
    let result = AgentSwarmResult::from_children(vec![AgentSwarmChildResult {
        index: 1,
        kind: AgentSwarmChildKind::Resume,
        item: None,
        agent_id: Some("agent-1".to_string()),
        outcome: AgentSwarmChildOutcome::Aborted,
        state: Some(AgentSwarmChildState::NotStarted),
        body: "cancelled".to_string(),
        usage: None,
    }]);
    let json = serde_json::to_value(&result).unwrap();
    assert_eq!(json["aborted"], 1);
    assert_eq!(json["children"][0]["kind"], "resume");
    assert_eq!(json["children"][0]["outcome"], "aborted");
    assert_eq!(json["children"][0]["state"], "not_started");
    let round: AgentSwarmResult = serde_json::from_value(json).unwrap();
    assert_eq!(round, result);
}

#[test]
fn agent_swarm_trigger_auto_exit_rules() {
    assert!(!AgentSwarmModeTrigger::Manual.should_auto_exit());
    assert!(AgentSwarmModeTrigger::Task.should_auto_exit());
    assert!(AgentSwarmModeTrigger::Tool.should_auto_exit());
}

#[test]
fn batch_violation_allows_single_swarm_alone() {
    assert_eq!(
        agent_swarm_batch_violation(["agent_swarm"].into_iter()),
        None
    );
}

#[test]
fn batch_violation_allows_batches_without_swarm() {
    assert_eq!(
        agent_swarm_batch_violation(["read_file", "write_file"].into_iter()),
        None
    );
}

#[test]
fn batch_violation_flags_swarm_mixed_with_other_tools() {
    assert_eq!(
        agent_swarm_batch_violation(["agent_swarm", "read_file"].into_iter()),
        Some(AgentSwarmBatchViolation::MixedWithOtherTools)
    );
    let message = AgentSwarmBatchViolation::MixedWithOtherTools.deny_message();
    assert!(message.contains("only tool call"));
}

#[test]
fn batch_violation_flags_multiple_swarms() {
    assert_eq!(
        agent_swarm_batch_violation(["agent_swarm", "agent_swarm"].into_iter()),
        Some(AgentSwarmBatchViolation::MultipleSwarms {
            has_other_tools: false
        })
    );
    assert_eq!(
        agent_swarm_batch_violation(["agent_swarm", "agent_swarm", "read_file"].into_iter()),
        Some(AgentSwarmBatchViolation::MultipleSwarms {
            has_other_tools: true
        })
    );
    let message = AgentSwarmBatchViolation::MultipleSwarms {
        has_other_tools: true,
    }
    .deny_message();
    assert!(message.contains("one swarm at a time"));
    assert!(message.contains("combined with other tools"));
}
