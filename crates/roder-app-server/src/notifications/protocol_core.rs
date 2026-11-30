use roder_api::events::RoderEvent;
use roder_protocol::{
    ApprovalRequestedNotification, ApprovalResolvedNotification, AutomationRunFailedNotification,
    AutomationRunNotification, AutomationRunSkippedNotification, ExternalToolCall,
    JsonRpcNotification, PlanExitRequestedNotification, PlanExitResolvedNotification,
    ThreadGoalClearedNotification, ThreadGoalUpdatedNotification,
    ToolExecutionRequestedNotification, ToolExecutionResolvedNotification, Turn,
    TurnCompletedNotification, TurnLifecycleUpdatedNotification, TurnStartedNotification,
    UserInputRequestedNotification, UserInputResolvedNotification,
    VerificationCompletedNotification, VerificationRequiredNotification,
    VerificationSkippedNotification,
};

use super::{
    automation_needs_input, protocol_notification, thread_status_notification,
    thread_status_notification_with_flags,
};

pub(super) fn notifications(event: &RoderEvent) -> Option<Vec<JsonRpcNotification>> {
    let notes = match event {
        RoderEvent::BackendUiUpdated(update) => {
            vec![protocol_notification("thread/backendUiUpdated", update)]
        }
        RoderEvent::BackendQueueUpdated(update) => {
            vec![protocol_notification("turn/backendQueueUpdated", update)]
        }
        RoderEvent::BackendModelUpdated(update) => {
            vec![protocol_notification("thread/backendModelUpdated", update)]
        }
        RoderEvent::ReliabilityRetryRecorded(update) => vec![protocol_notification(
            "thread/retryRecorded",
            serde_json::json!({
                "context": update.context,
                "decision": update.decision,
                "attempt": update.attempt,
                "maxAttempts": update.max_attempts,
                "delayMs": update.delay_ms,
            }),
        )],
        RoderEvent::InferenceEventReceived(event) => {
            let roder_api::inference::InferenceEvent::ProviderMetadata(metadata) = &event.event
            else {
                return Some(Vec::new());
            };
            let Some(caption) = metadata
                .get("claude_code_working_status")
                .and_then(serde_json::Value::as_str)
            else {
                return Some(Vec::new());
            };
            vec![protocol_notification(
                "turn/progress",
                serde_json::json!({
                    "threadId": event.thread_id, "turnId": event.turn_id, "workingStatus": caption,
                }),
            )]
        }
        RoderEvent::ToolOutputDelta(event) => vec![protocol_notification(
            "thread/toolOutputDelta",
            serde_json::json!({
                "threadId": event.thread_id, "turnId": event.turn_id,
                "toolId": event.tool_id, "delta": event.delta,
            }),
        )],
        RoderEvent::FileChanged(event) => vec![protocol_notification(
            "thread/fileChanged",
            serde_json::json!({
                "threadId": event.thread_id, "turnId": event.turn_id,
                "path": event.path, "changeType": event.change_type,
            }),
        )],
        RoderEvent::InferenceRoutingDecision(event) => {
            vec![protocol_notification(
                "inference/routing/decision",
                roder_protocol::InferenceRoutingDecisionEvent::from(event.clone()),
            )]
        }
        RoderEvent::HookRunRecorded(event) => {
            vec![protocol_notification("hook/run", event.clone())]
        }
        RoderEvent::TurnStarted(event) => {
            let turn = Turn {
                id: event.turn_id.clone(),
                items: Vec::new(),
                items_view: "default".to_string(),
                status: "inProgress".to_string(),
                error: None,
                started_at: Some(event.timestamp.unix_timestamp()),
                completed_at: None,
                duration_ms: None,
                usage: None,
                finish_reason: None,
            };
            vec![
                protocol_notification(
                    "turn/started",
                    TurnStartedNotification {
                        thread_id: event.thread_id.clone(),
                        turn,
                    },
                ),
                thread_status_notification(
                    &event.thread_id,
                    "running",
                    Some(event.turn_id.clone()),
                ),
            ]
        }
        RoderEvent::TurnLifecycleUpdated(event) => {
            let (status, active_turn_id, active_flags) = match event.state {
                roder_api::lifecycle::TurnLifecycleState::Running => {
                    ("running", Some(event.turn_id.clone()), Vec::new())
                }
                roder_api::lifecycle::TurnLifecycleState::InterruptRequested => (
                    "running",
                    Some(event.turn_id.clone()),
                    vec!["interrupting".to_string()],
                ),
                roder_api::lifecycle::TurnLifecycleState::Interrupted
                | roder_api::lifecycle::TurnLifecycleState::Completed
                | roder_api::lifecycle::TurnLifecycleState::Failed
                | roder_api::lifecycle::TurnLifecycleState::RecoveryNeeded => {
                    ("idle", None, Vec::new())
                }
            };
            vec![
                protocol_notification(
                    "turn/lifecycleUpdated",
                    TurnLifecycleUpdatedNotification {
                        thread_id: event.thread_id.clone(),
                        turn_id: event.turn_id.clone(),
                        lifecycle: event.clone(),
                    },
                ),
                thread_status_notification_with_flags(
                    &event.thread_id,
                    status,
                    active_turn_id,
                    active_flags,
                ),
            ]
        }
        RoderEvent::ThreadGoalUpdated(event) => vec![protocol_notification(
            "thread/goal/updated",
            ThreadGoalUpdatedNotification {
                thread_id: event.thread_id.clone(),
                goal: event.goal.clone(),
            },
        )],
        RoderEvent::ThreadGoalCleared(event) => vec![protocol_notification(
            "thread/goal/cleared",
            ThreadGoalClearedNotification {
                thread_id: event.thread_id.clone(),
            },
        )],
        RoderEvent::ApprovalRequested(event) => vec![
            protocol_notification(
                "thread/approvalRequested",
                ApprovalRequestedNotification {
                    thread_id: event.thread_id.clone(),
                    turn_id: event.turn_id.clone(),
                    approval_id: event.approval_id.clone(),
                    tool_id: event.tool_id.clone(),
                    tool_name: event.tool_name.clone(),
                    reason: event.reason.clone(),
                },
            ),
            thread_status_notification_with_flags(
                &event.thread_id,
                "running",
                Some(event.turn_id.clone()),
                vec!["approvalRequired".to_string()],
            ),
        ],
        RoderEvent::ApprovalResolved(event) => vec![
            protocol_notification(
                "thread/approvalResolved",
                ApprovalResolvedNotification {
                    thread_id: event.thread_id.clone(),
                    turn_id: event.turn_id.clone(),
                    approval_id: event.approval_id.clone(),
                    tool_id: event.tool_id.clone(),
                    tool_name: event.tool_name.clone(),
                    approved: event.approved,
                },
            ),
            thread_status_notification(&event.thread_id, "running", Some(event.turn_id.clone())),
        ],
        RoderEvent::ExternalToolCallRequested(event) => vec![
            protocol_notification(
                "thread/toolExecutionRequested",
                ToolExecutionRequestedNotification {
                    executor: None,
                    thread_id: event.thread_id.clone(),
                    turn_id: event.turn_id.clone(),
                    request_id: event.request_id.clone(),
                    call: ExternalToolCall {
                        id: event.tool_id.clone(),
                        name: event.tool_name.clone(),
                        arguments: event.arguments.clone(),
                    },
                },
            ),
            thread_status_notification_with_flags(
                &event.thread_id,
                "running",
                Some(event.turn_id.clone()),
                vec!["externalToolPending".to_string()],
            ),
        ],
        RoderEvent::ExternalToolCallResolved(event) => vec![
            protocol_notification(
                "thread/toolExecutionResolved",
                ToolExecutionResolvedNotification {
                    thread_id: event.thread_id.clone(),
                    turn_id: event.turn_id.clone(),
                    request_id: event.request_id.clone(),
                    tool_id: event.tool_id.clone(),
                    tool_name: event.tool_name.clone(),
                    outcome: event.outcome,
                    is_error: event.is_error,
                },
            ),
            thread_status_notification(&event.thread_id, "running", Some(event.turn_id.clone())),
        ],
        RoderEvent::UserInputRequested(event) => vec![
            protocol_notification(
                "thread/userInputRequested",
                UserInputRequestedNotification {
                    thread_id: event.thread_id.clone(),
                    turn_id: event.turn_id.clone(),
                    request_id: event.request_id.clone(),
                    questions: event.questions.clone(),
                },
            ),
            thread_status_notification_with_flags(
                &event.thread_id,
                "running",
                Some(event.turn_id.clone()),
                vec!["userInputRequired".to_string()],
            ),
        ],
        RoderEvent::UserInputResolved(event) => vec![
            protocol_notification(
                "thread/userInputResolved",
                UserInputResolvedNotification {
                    thread_id: event.thread_id.clone(),
                    turn_id: event.turn_id.clone(),
                    request_id: event.request_id.clone(),
                    answers: event.answers.clone(),
                },
            ),
            thread_status_notification(&event.thread_id, "running", Some(event.turn_id.clone())),
        ],
        RoderEvent::PolicyExitPlanRequested(event) => vec![
            protocol_notification(
                "thread/planExitRequested",
                PlanExitRequestedNotification {
                    thread_id: event.thread_id.clone(),
                    turn_id: event.turn_id.clone(),
                    request_id: event.request_id.clone(),
                    target_mode: event.target_mode,
                    plan_summary: event.plan_summary.clone(),
                    next_steps: event.next_steps.clone(),
                },
            ),
            thread_status_notification_with_flags(
                &event.thread_id,
                "running",
                Some(event.turn_id.clone()),
                vec!["planExitRequired".to_string()],
            ),
        ],
        RoderEvent::PolicyExitPlanResolved(event) => vec![
            protocol_notification(
                "thread/planExitResolved",
                PlanExitResolvedNotification {
                    thread_id: event.thread_id.clone(),
                    turn_id: event.turn_id.clone(),
                    request_id: event.request_id.clone(),
                    approved: event.approved,
                    target_mode: event.target_mode,
                    resolved_mode: event.resolved_mode,
                },
            ),
            thread_status_notification(&event.thread_id, "running", Some(event.turn_id.clone())),
        ],
        RoderEvent::TurnCompleted(event) => {
            let turn = Turn {
                id: event.turn_id.clone(),
                items: Vec::new(),
                items_view: "default".to_string(),
                status: "completed".to_string(),
                error: None,
                started_at: None,
                completed_at: Some(event.timestamp.unix_timestamp()),
                duration_ms: None,
                usage: event.usage.clone(),
                finish_reason: event.finish_reason.clone(),
            };
            vec![
                protocol_notification(
                    "turn/completed",
                    TurnCompletedNotification {
                        thread_id: event.thread_id.clone(),
                        turn,
                    },
                ),
                thread_status_notification(&event.thread_id, "idle", None),
            ]
        }
        RoderEvent::VerificationRequired(event) => vec![protocol_notification(
            "verification/required",
            VerificationRequiredNotification {
                thread_id: event.thread_id.clone(),
                turn_id: event.turn_id.clone(),
                reason: event.reason.clone(),
                changed_files: event.changed_files.clone(),
                tool_evidence: event.tool_evidence.clone(),
                tests_run: event.tests_run.clone(),
                open_gaps: event.open_gaps.clone(),
            },
        )],
        RoderEvent::VerificationCompleted(event) => vec![protocol_notification(
            "verification/completed",
            VerificationCompletedNotification {
                thread_id: event.thread_id.clone(),
                turn_id: event.turn_id.clone(),
                passed: event.passed,
                changed_files: event.changed_files.clone(),
                tool_evidence: event.tool_evidence.clone(),
                tests_run: event.tests_run.clone(),
                open_gaps: event.open_gaps.clone(),
            },
        )],
        RoderEvent::VerificationSkipped(event) => vec![protocol_notification(
            "verification/skipped",
            VerificationSkippedNotification {
                thread_id: event.thread_id.clone(),
                turn_id: event.turn_id.clone(),
                reason: event.reason.clone(),
            },
        )],
        RoderEvent::AutomationStarted(event) => vec![protocol_notification(
            "automations/runStarted",
            AutomationRunNotification {
                run: event.run.clone(),
            },
        )],
        RoderEvent::AutomationCompleted(event) => vec![protocol_notification(
            "automations/runCompleted",
            AutomationRunNotification {
                run: event.run.clone(),
            },
        )],
        RoderEvent::AutomationFailed(event) => {
            let failed = protocol_notification(
                "automations/runFailed",
                AutomationRunFailedNotification {
                    run: event.run.clone(),
                    error: event.error.clone(),
                },
            );
            if automation_needs_input(&event.error) {
                vec![
                    failed,
                    protocol_notification(
                        "automations/needsInput",
                        AutomationRunFailedNotification {
                            run: event.run.clone(),
                            error: event.error.clone(),
                        },
                    ),
                ]
            } else {
                vec![failed]
            }
        }
        RoderEvent::AutomationSkipped(event) => vec![protocol_notification(
            "automations/runSkipped",
            AutomationRunSkippedNotification {
                run: event.run.clone(),
                reason: event.reason.clone(),
            },
        )],
        RoderEvent::TurnFailed(event) => {
            let turn = Turn {
                id: event.turn_id.clone(),
                items: Vec::new(),
                items_view: "default".to_string(),
                status: "failed".to_string(),
                error: Some(serde_json::json!({ "message": event.error })),
                started_at: None,
                completed_at: Some(event.timestamp.unix_timestamp()),
                duration_ms: None,
                usage: event.usage.clone(),
                finish_reason: None,
            };
            vec![
                protocol_notification(
                    "turn/completed",
                    TurnCompletedNotification {
                        thread_id: event.thread_id.clone(),
                        turn,
                    },
                ),
                thread_status_notification(&event.thread_id, "idle", None),
            ]
        }
        RoderEvent::TurnInterrupted(event) => {
            let turn = Turn {
                id: event.turn_id.clone(),
                items: Vec::new(),
                items_view: "default".to_string(),
                status: "interrupted".to_string(),
                error: None,
                started_at: None,
                completed_at: Some(event.timestamp.unix_timestamp()),
                duration_ms: None,
                usage: event.usage.clone(),
                finish_reason: None,
            };
            vec![
                protocol_notification(
                    "turn/completed",
                    TurnCompletedNotification {
                        thread_id: event.thread_id.clone(),
                        turn,
                    },
                ),
                thread_status_notification(&event.thread_id, "idle", None),
            ]
        }
        _ => return None,
    };
    Some(notes)
}
