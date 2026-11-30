use std::sync::Arc;

use roder_api::events::{EventEnvelope, RoderEvent};
use roder_api::notifications::{Notification, NotificationKind};
use roder_api::thread::{ThreadItemDelta, ThreadItemEvent, ThreadItemEventKind};
use roder_core::Runtime;
use roder_protocol::{
    JsonRpcNotification, Thread, ThreadStartedNotification, ThreadStatus,
    ThreadStatusChangedNotification,
};
use roder_tasks::BackgroundRunner;
use time::OffsetDateTime;
use tokio::sync::broadcast;

#[cfg(test)]
mod interrupted_tests;
mod protocol_core;
mod protocol_domain;
#[cfg(test)]
mod tests;

pub(crate) fn spawn_task_event_bridge(runtime: Arc<Runtime>, tasks: BackgroundRunner) {
    let mut task_events = tasks.subscribe();
    tokio::spawn(async move {
        while let Ok(event) = task_events.recv().await {
            runtime.bus.emit(event);
        }
    });
}

pub(crate) fn spawn_protocol_notification_bridge(
    runtime: Arc<Runtime>,
    notifications: broadcast::Sender<JsonRpcNotification>,
) {
    let mut events = runtime.subscribe_events();
    tokio::spawn(async move {
        while let Ok(envelope) = events.recv().await {
            match crate::item_stream::item_stream_notifications_for_event(&runtime, &envelope).await
            {
                Ok(item_notifications) => {
                    for notification in item_notifications {
                        let _ = notifications.send(notification);
                    }
                }
                Err(err) => {
                    eprintln!(
                        "warning: failed to record item stream event for {}: {err:#}",
                        envelope.kind
                    );
                    if let Some(notification) =
                        item_stream_persistence_failure_notification(&envelope)
                    {
                        let _ = notifications.send(notification);
                    }
                }
            }
            for notification in protocol_notifications_for_event(&envelope.event) {
                let _ = notifications.send(notification);
            }
        }
    });
}

pub(crate) fn thread_started_notification(thread: Thread) -> JsonRpcNotification {
    protocol_notification("thread/started", ThreadStartedNotification { thread })
}

pub(crate) fn protocol_notifications_for_event(event: &RoderEvent) -> Vec<JsonRpcNotification> {
    protocol_core::notifications(event)
        .or_else(|| protocol_domain::notifications(event))
        .unwrap_or_default()
}

pub(super) fn protocol_notification<T: serde::Serialize>(
    method: &str,
    params: T,
) -> JsonRpcNotification {
    JsonRpcNotification {
        jsonrpc: "2.0".to_string(),
        method: method.to_string(),
        params: serde_json::to_value(params).unwrap(),
    }
}

pub(crate) fn thread_item_event_notification(
    event: &ThreadItemEvent,
) -> Option<JsonRpcNotification> {
    let method = match &event.event {
        ThreadItemEventKind::ItemStarted { .. } => "item/started",
        ThreadItemEventKind::ItemCompleted { .. } => "item/completed",
        ThreadItemEventKind::ItemDelta { delta, .. } => match delta {
            ThreadItemDelta::AgentMessageText { .. } => "item/agentMessage/delta",
            ThreadItemDelta::ReasoningText { .. } => "item/reasoning/textDelta",
            ThreadItemDelta::ReasoningSummaryPartAdded { .. } => "item/reasoning/summaryPartAdded",
            ThreadItemDelta::ReasoningSummaryText { .. } => "item/reasoning/summaryTextDelta",
        },
    };
    Some(protocol_notification(
        method,
        roder_protocol::ThreadItemEvent::from(event.clone()),
    ))
}

pub(super) fn automation_needs_input(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    error.contains("interactive input")
        || error.contains("user input")
        || error.contains("approval")
}

pub(super) fn thread_status_notification(
    thread_id: &str,
    status: &str,
    active_turn_id: Option<String>,
) -> JsonRpcNotification {
    thread_status_notification_with_flags(thread_id, status, active_turn_id, Vec::new())
}

pub(super) fn thread_status_notification_with_flags(
    thread_id: &str,
    status: &str,
    active_turn_id: Option<String>,
    active_flags: Vec<String>,
) -> JsonRpcNotification {
    protocol_notification(
        "thread/status/changed",
        ThreadStatusChangedNotification {
            thread_id: thread_id.to_string(),
            status: ThreadStatus {
                kind: status.to_string(),
                active_turn_id,
                active_flags,
            },
        },
    )
}

fn item_stream_persistence_failure_notification(
    envelope: &EventEnvelope,
) -> Option<JsonRpcNotification> {
    Some(thread_status_notification_with_flags(
        envelope.thread_id.as_deref()?,
        "running",
        envelope.turn_id.clone(),
        vec!["itemPersistenceFailed".to_string()],
    ))
}

pub(crate) fn spawn_runtime_event_handlers(runtime: Arc<Runtime>, tasks: BackgroundRunner) {
    let mut events = runtime.subscribe_events();
    tokio::spawn(async move {
        while let Ok(envelope) = events.recv().await {
            let _ = tasks.handle_event(&envelope).await;
            if let Some(notification) = notification_for_event(&envelope.event) {
                for sink in &runtime.registry().notification_sinks {
                    let _ = sink.deliver(notification.clone()).await;
                }
            }
        }
    });
}

fn notification_for_event(event: &RoderEvent) -> Option<Notification> {
    let timestamp = OffsetDateTime::now_utc();
    match event {
        RoderEvent::ApprovalRequested(event) => Some(Notification {
            id: format!("approval-{}", event.approval_id),
            kind: NotificationKind::NeedsInput,
            title: "Approval needed".to_string(),
            body: Some(format!("{} is waiting for approval", event.tool_name)),
            task_id: None,
            thread_id: Some(event.thread_id.clone()),
            turn_id: Some(event.turn_id.clone()),
            timestamp,
            metadata: serde_json::json!({ "tool_id": event.tool_id }),
        }),
        RoderEvent::UserInputRequested(event) => Some(Notification {
            id: format!("user-input-{}", event.request_id),
            kind: NotificationKind::NeedsInput,
            title: "Input needed".to_string(),
            body: Some("The agent is waiting for a user choice.".to_string()),
            task_id: None,
            thread_id: Some(event.thread_id.clone()),
            turn_id: Some(event.turn_id.clone()),
            timestamp,
            metadata: serde_json::json!({ "request_id": event.request_id }),
        }),
        RoderEvent::TurnCompleted(event) => Some(Notification {
            id: format!("turn-idle-{}", event.turn_id),
            kind: NotificationKind::TurnIdle,
            title: "Turn finished".to_string(),
            body: None,
            task_id: None,
            thread_id: Some(event.thread_id.clone()),
            turn_id: Some(event.turn_id.clone()),
            timestamp,
            metadata: serde_json::json!({}),
        }),
        RoderEvent::TaskCompleted(event) => Some(Notification {
            id: format!("task-completed-{}", event.task_id),
            kind: NotificationKind::TaskCompleted,
            title: "Task completed".to_string(),
            body: Some(format!("{} finished", event.task_id)),
            task_id: Some(event.task_id.clone()),
            thread_id: event.thread_id.clone(),
            turn_id: event.turn_id.clone(),
            timestamp,
            metadata: serde_json::json!({ "exit_code": event.exit_code }),
        }),
        RoderEvent::TaskFailed(event) => Some(Notification {
            id: format!("task-failed-{}", event.task_id),
            kind: NotificationKind::TaskFailed,
            title: "Task failed".to_string(),
            body: Some(event.error.clone()),
            task_id: Some(event.task_id.clone()),
            thread_id: event.thread_id.clone(),
            turn_id: event.turn_id.clone(),
            timestamp,
            metadata: serde_json::json!({}),
        }),
        RoderEvent::AutomationStarted(event) => Some(Notification {
            id: format!("automation-started-{}", event.run.run_id),
            kind: NotificationKind::Custom("automation_started".to_string()),
            title: "Automation started".to_string(),
            body: Some(format!("{} is running", event.run.automation_id)),
            task_id: event.run.task_id.clone(),
            thread_id: event.run.thread_id.clone(),
            turn_id: event.run.turn_id.clone(),
            timestamp,
            metadata: serde_json::json!({ "automation_id": event.run.automation_id, "run_id": event.run.run_id }),
        }),
        RoderEvent::AutomationCompleted(event) => Some(Notification {
            id: format!("automation-completed-{}", event.run.run_id),
            kind: NotificationKind::Custom("automation_completed".to_string()),
            title: "Automation completed".to_string(),
            body: Some(format!("{} completed", event.run.automation_id)),
            task_id: event.run.task_id.clone(),
            thread_id: event.run.thread_id.clone(),
            turn_id: event.run.turn_id.clone(),
            timestamp,
            metadata: serde_json::json!({ "automation_id": event.run.automation_id, "run_id": event.run.run_id }),
        }),
        RoderEvent::AutomationFailed(event) if automation_needs_input(&event.error) => {
            Some(Notification {
                id: format!("automation-needs-input-{}", event.run.run_id),
                kind: NotificationKind::NeedsInput,
                title: "Automation needs input".to_string(),
                body: Some(event.error.clone()),
                task_id: event.run.task_id.clone(),
                thread_id: event.run.thread_id.clone(),
                turn_id: event.run.turn_id.clone(),
                timestamp,
                metadata: serde_json::json!({ "automation_id": event.run.automation_id, "run_id": event.run.run_id }),
            })
        }
        RoderEvent::AutomationFailed(event) => Some(Notification {
            id: format!("automation-failed-{}", event.run.run_id),
            kind: NotificationKind::Custom("automation_failed".to_string()),
            title: "Automation failed".to_string(),
            body: Some(event.error.clone()),
            task_id: event.run.task_id.clone(),
            thread_id: event.run.thread_id.clone(),
            turn_id: event.run.turn_id.clone(),
            timestamp,
            metadata: serde_json::json!({ "automation_id": event.run.automation_id, "run_id": event.run.run_id }),
        }),
        RoderEvent::AutomationSkipped(event) => Some(Notification {
            id: format!("automation-skipped-{}", event.run.run_id),
            kind: NotificationKind::Custom("automation_skipped".to_string()),
            title: "Automation skipped".to_string(),
            body: Some(event.reason.clone()),
            task_id: event.run.task_id.clone(),
            thread_id: event.run.thread_id.clone(),
            turn_id: event.run.turn_id.clone(),
            timestamp,
            metadata: serde_json::json!({ "automation_id": event.run.automation_id, "run_id": event.run.run_id }),
        }),
        _ => None,
    }
}
