use roder_api::events::RoderEvent;
use roder_protocol::{
    JsonRpcNotification, TeamCleanupCompletedNotification, TeamDescriptor,
    TeamMemberCompletedNotification, TeamMemberMessageDeltaNotification,
    TeamMemberStartedNotification, TeamMemberStatusChangedNotification, TeamStartedNotification,
};

use super::protocol_notification;

pub(super) fn notifications(event: &RoderEvent) -> Option<Vec<JsonRpcNotification>> {
    let notes = match event {
        RoderEvent::TeamStarted(event) => vec![protocol_notification(
            "team/started",
            TeamStartedNotification {
                team: TeamDescriptor {
                    id: event.team_id.clone(),
                    lead_thread_id: event.lead_thread_id.clone(),
                    display_mode: event.display_mode,
                    members: event.members.clone(),
                    tasks: event.tasks.clone(),
                },
            },
        )],
        RoderEvent::TeamMemberStarted(event) => vec![protocol_notification(
            "team/member/started",
            TeamMemberStartedNotification {
                team_id: event.team_id.clone(),
                member: event.member.clone(),
            },
        )],
        RoderEvent::TeamMemberStatusChanged(event) => vec![protocol_notification(
            "team/member/statusChanged",
            TeamMemberStatusChangedNotification {
                team_id: event.team_id.clone(),
                member_id: event.member_id.clone(),
                status: event.status,
            },
        )],
        RoderEvent::TeamMemberMessageDelta(event) => vec![protocol_notification(
            "team/member/messageDelta",
            TeamMemberMessageDeltaNotification {
                team_id: event.team_id.clone(),
                member_id: event.member_id.clone(),
                turn_id: event.turn_id.clone(),
                delta: event.delta.clone(),
            },
        )],
        RoderEvent::TeamMemberCompleted(event) => vec![protocol_notification(
            "team/member/completed",
            TeamMemberCompletedNotification {
                team_id: event.team_id.clone(),
                member_id: event.member_id.clone(),
                turn_id: event.turn_id.clone(),
                status: event.status,
                final_message: event.final_message.clone(),
                error: event.error.clone(),
            },
        )],
        RoderEvent::TeamCleanupCompleted(event) => vec![protocol_notification(
            "team/cleanupCompleted",
            TeamCleanupCompletedNotification {
                team_id: event.team_id.clone(),
                forced: event.forced,
            },
        )],
        RoderEvent::AgentSwarmModeChanged(event) => {
            vec![protocol_notification(
                "agentSwarm/modeChanged",
                event.clone(),
            )]
        }
        RoderEvent::UltraModeChanged(event) => {
            vec![protocol_notification("ultra/modeChanged", event.clone())]
        }
        RoderEvent::AgentSwarmStarted(event) => {
            vec![protocol_notification("agentSwarm/started", event.clone())]
        }
        RoderEvent::AgentSwarmProgress(event) => {
            vec![protocol_notification("agentSwarm/progress", event.clone())]
        }
        RoderEvent::AgentSwarmCompleted(event) => {
            vec![protocol_notification("agentSwarm/completed", event.clone())]
        }
        RoderEvent::SubagentTraceCreated(event) => {
            vec![protocol_notification(
                "turn/subagentTraceCreated",
                event.clone(),
            )]
        }
        RoderEvent::SubagentTraceDelta(event) => {
            vec![protocol_notification(
                "turn/subagentTraceDelta",
                event.clone(),
            )]
        }
        RoderEvent::SubagentTraceStatusChanged(event) => vec![protocol_notification(
            "turn/subagentTraceStatusChanged",
            event.clone(),
        )],
        RoderEvent::SubagentTraceCompleted(event) => {
            vec![protocol_notification(
                "turn/subagentTraceCompleted",
                event.clone(),
            )]
        }
        RoderEvent::SubagentTraceFailed(event) => {
            vec![protocol_notification(
                "turn/subagentTraceFailed",
                event.clone(),
            )]
        }
        RoderEvent::PlanReviewCreated(event) => {
            vec![protocol_notification("plan/reviewCreated", event.clone())]
        }
        RoderEvent::PlanReviewStatusChanged(event) => {
            vec![protocol_notification(
                "plan/reviewStatusChanged",
                event.clone(),
            )]
        }
        RoderEvent::PlanReviewCommentAdded(event) => {
            vec![protocol_notification(
                "plan/reviewCommentAdded",
                event.clone(),
            )]
        }
        RoderEvent::PlanReviewRewritten(event) => {
            vec![protocol_notification("plan/reviewRewritten", event.clone())]
        }
        RoderEvent::PlanReviewApproved(event) => {
            vec![protocol_notification("plan/reviewApproved", event.clone())]
        }
        RoderEvent::PlanReviewRejected(event) => {
            vec![protocol_notification("plan/reviewRejected", event.clone())]
        }
        RoderEvent::PatchProgress(event) => vec![protocol_notification(
            "item/applyPatch/progress",
            event.clone(),
        )],
        RoderEvent::HunkRecorded(event) => {
            vec![protocol_notification("hunk/recorded", event.clone())]
        }
        RoderEvent::WorkspaceChangeObserved(event) => {
            vec![protocol_notification(
                "workspace/changeObserved",
                event.clone(),
            )]
        }
        RoderEvent::HunkRollbackRequested(event) => {
            vec![protocol_notification(
                "hunk/rollbackRequested",
                event.clone(),
            )]
        }
        RoderEvent::HunkRollbackCompleted(event) => {
            vec![protocol_notification(
                "hunk/rollbackCompleted",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowImportsDetected(event) => {
            vec![protocol_notification(
                "workflow/importsDetected",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowImportPreviewed(event) => {
            vec![protocol_notification(
                "workflow/importPreviewed",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowImportEnabled(event) => {
            vec![protocol_notification(
                "workflow/importEnabled",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowImportDisabled(event) => {
            vec![protocol_notification(
                "workflow/importDisabled",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowImportStale(event) => {
            vec![protocol_notification("workflow/importStale", event.clone())]
        }
        RoderEvent::WorkflowImportFailed(event) => {
            vec![protocol_notification(
                "workflow/importFailed",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowRunDrafted(event) => {
            vec![protocol_notification("workflows/drafted", event.clone())]
        }
        RoderEvent::WorkflowApprovalRequested(event) => {
            vec![protocol_notification(
                "workflows/approvalRequested",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowRunApproved(event) => {
            vec![protocol_notification("workflows/approved", event.clone())]
        }
        RoderEvent::WorkflowRunDenied(event) => {
            vec![protocol_notification("workflows/denied", event.clone())]
        }
        RoderEvent::WorkflowRunQueued(event) => {
            vec![protocol_notification("workflows/queued", event.clone())]
        }
        RoderEvent::WorkflowRunStarted(event) => {
            vec![protocol_notification("workflows/started", event.clone())]
        }
        RoderEvent::WorkflowPhaseStarted(event) => {
            vec![protocol_notification(
                "workflows/phaseStarted",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowPhaseCompleted(event) => {
            vec![protocol_notification(
                "workflows/phaseCompleted",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowAgentQueued(event) => {
            vec![protocol_notification(
                "workflows/agentQueued",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowAgentStarted(event) => {
            vec![protocol_notification(
                "workflows/agentStarted",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowAgentCompleted(event) => {
            vec![protocol_notification(
                "workflows/agentCompleted",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowAgentFailed(event) => {
            vec![protocol_notification(
                "workflows/agentFailed",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowOutputRecorded(event) => {
            vec![protocol_notification(
                "workflows/outputRecorded",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowCheckpointRecorded(event) => {
            vec![protocol_notification(
                "workflows/checkpointRecorded",
                event.clone(),
            )]
        }
        RoderEvent::WorkflowRunPaused(event) => {
            vec![protocol_notification("workflows/paused", event.clone())]
        }
        RoderEvent::WorkflowRunResumed(event) => {
            vec![protocol_notification("workflows/resumed", event.clone())]
        }
        RoderEvent::WorkflowRunStopped(event) => {
            vec![protocol_notification("workflows/stopped", event.clone())]
        }
        RoderEvent::WorkflowRunCompleted(event) => {
            vec![protocol_notification("workflows/completed", event.clone())]
        }
        RoderEvent::WorkflowRunFailed(event) => {
            vec![protocol_notification("workflows/failed", event.clone())]
        }
        RoderEvent::RoadmapChanged(event) => {
            vec![
                protocol_notification("roadmap/changed", event.clone()),
                protocol_notification("roadmap/taskChanged", event.clone()),
                protocol_notification("roadmap/threadChanged", event.clone()),
            ]
        }
        RoderEvent::MediaArtifactCreated(event) => {
            vec![protocol_notification(
                "media/artifactCreated",
                event.clone(),
            )]
        }
        RoderEvent::MediaArtifactUpdated(event) => {
            vec![protocol_notification(
                "media/artifactUpdated",
                event.clone(),
            )]
        }
        RoderEvent::MediaArtifactDeleted(event) => {
            vec![protocol_notification(
                "media/artifactDeleted",
                event.clone(),
            )]
        }
        RoderEvent::MediaPreviewReady(event) => {
            vec![protocol_notification("media/previewReady", event.clone())]
        }
        RoderEvent::MemorySaved(event) => {
            vec![protocol_notification("memory/saved", event.clone())]
        }
        RoderEvent::MemoryUpdated(event) => {
            vec![protocol_notification("memory/updated", event.clone())]
        }
        RoderEvent::MemoryDeleted(event) => {
            vec![protocol_notification("memory/deleted", event.clone())]
        }
        RoderEvent::MemoryQueried(event) => {
            vec![protocol_notification("memory/queried", event.clone())]
        }
        RoderEvent::MemoryRecallReady(event) => {
            vec![protocol_notification("memory/recallReady", event.clone())]
        }
        RoderEvent::MemoryReembedQueued(event) => {
            vec![protocol_notification("memory/reembedQueued", event.clone())]
        }
        RoderEvent::MemoryProviderChanged(event) => {
            vec![protocol_notification(
                "memory/providerChanged",
                event.clone(),
            )]
        }
        RoderEvent::MemoryObservationRecorded(event) => {
            vec![protocol_notification(
                "memory/observationRecorded",
                event.clone(),
            )]
        }
        RoderEvent::KnowledgeSaved(event) => {
            vec![protocol_notification("knowledge/saved", event.clone())]
        }
        RoderEvent::KnowledgeUpdated(event) => {
            vec![protocol_notification("knowledge/updated", event.clone())]
        }
        RoderEvent::KnowledgeArchived(event) => {
            vec![protocol_notification("knowledge/archived", event.clone())]
        }
        RoderEvent::KnowledgeLinked(event) => {
            vec![protocol_notification("knowledge/linked", event.clone())]
        }
        RoderEvent::ReviewStarted(event) => {
            vec![protocol_notification("review/started", event.clone())]
        }
        RoderEvent::ReviewCompleted(event) => {
            vec![protocol_notification("review/completed", event.clone())]
        }
        RoderEvent::ReviewFailed(event) => {
            vec![protocol_notification("review/failed", event.clone())]
        }
        RoderEvent::ReviewPublished(event) => {
            vec![protocol_notification("review/published", event.clone())]
        }
        _ => return None,
    };
    Some(notes)
}
