use super::{EventSource, RoderEvent};

impl RoderEvent {
    pub fn kind(&self) -> &'static str {
        match self {
            RoderEvent::RuntimeStarted(_) => "runtime.started",
            RoderEvent::ExtensionRegistered(_) => "extension.registered",
            RoderEvent::ExtensionEventEmitted(_) => "extension.event",
            RoderEvent::EventSinkFailed(_) => "extension.event_sink_failed",
            RoderEvent::ThreadCreated(_) => "thread.created",
            RoderEvent::ThreadLoaded(_) => "thread.loaded",
            RoderEvent::ThreadForkRequested(_) => "thread.fork_requested",
            RoderEvent::ThreadForked(_) => "thread.forked",
            RoderEvent::ThreadForkFailed(_) => "thread.fork_failed",
            RoderEvent::ThreadForkRemoved(_) => "thread.fork_removed",
            RoderEvent::TurnStarted(_) => "turn.started",
            RoderEvent::ContextAssemblyStarted(_) => "context.assembly_started",
            RoderEvent::ContextBlockAdded(_) => "context.block_added",
            RoderEvent::ContextAssemblyCompleted(_) => "context.assembly_completed",
            RoderEvent::ContextEntrypointCandidatesInjected(_) => {
                "context.entrypoint_candidates_injected"
            }
            RoderEvent::ContextCompactionStarted(_) => "context.compaction_started",
            RoderEvent::ContextCompactionRecorded(_) => "context.compaction_recorded",
            RoderEvent::ContextCompactionSkipped(_) => "context.compaction_skipped",
            RoderEvent::InferenceRoutingDecision(_) => "inference.routing_decision",
            RoderEvent::InferenceStarted(_) => "inference.started",
            RoderEvent::InferenceEventReceived(_) => "inference.event_received",
            RoderEvent::ToolCallRequested(_) => "tool.call_requested",
            RoderEvent::HookRunRecorded(_) => "hook.run_recorded",
            RoderEvent::ToolCallValidationRecorded(_) => "tool.call_validation",
            RoderEvent::ReliabilityFailureRecorded(_) => "reliability.failure",
            RoderEvent::ReliabilityRetryRecorded(_) => "reliability.retry",
            RoderEvent::ReliabilityLimitRecorded(_) => "reliability.limit",
            RoderEvent::ReliabilityMetricRecorded(_) => "reliability.metric",
            RoderEvent::CodeIndexingStarted(_) => "code_index.started",
            RoderEvent::CodeIndexChunked(_) => "code_index.chunked",
            RoderEvent::CodeIndexEmbedded(_) => "code_index.embedded",
            RoderEvent::CodeIndexReady(_) => "code_index.ready",
            RoderEvent::CodeIndexStale(_) => "code_index.stale",
            RoderEvent::CodeIndexFailed(_) => "code_index.failed",
            RoderEvent::CodeIndexProofFilteredResultDropped(_) => {
                "code_index.proof_filtered_result_dropped"
            }
            RoderEvent::ApprovalRequested(_) => "approval.requested",
            RoderEvent::ApprovalResolved(_) => "approval.resolved",
            RoderEvent::ExternalToolCallRequested(_) => "external_tool.requested",
            RoderEvent::ExternalToolCallResolved(_) => "external_tool.resolved",
            RoderEvent::UserInputRequested(_) => "user_input.requested",
            RoderEvent::UserInputResolved(_) => "user_input.resolved",
            RoderEvent::BackendUiUpdated(_) => "backend.ui_updated",
            RoderEvent::BackendQueueUpdated(_) => "backend.queue_updated",
            RoderEvent::BackendModelUpdated(_) => "backend.model_updated",
            RoderEvent::TaskLedgerUpdated(_) => "task_ledger.updated",
            RoderEvent::VerificationRequired(_) => "verification.required",
            RoderEvent::VerificationCompleted(_) => "verification.completed",
            RoderEvent::VerificationSkipped(_) => "verification.skipped",
            RoderEvent::PolicyDecisionRecorded(_) => "policy.decision",
            RoderEvent::PolicyBypassActive(_) => "policy.bypass_active",
            RoderEvent::PolicyModeChanged(_) => "policy.mode_changed",
            RoderEvent::AgentSwarmModeChanged(_) => "agent_swarm.mode_changed",
            RoderEvent::AgentSwarmStarted(_) => "agent_swarm.started",
            RoderEvent::AgentSwarmProgress(_) => "agent_swarm.progress",
            RoderEvent::AgentSwarmCompleted(_) => "agent_swarm.completed",
            RoderEvent::UltraModeChanged(_) => "ultra.mode_changed",
            RoderEvent::PolicyExitPlanRequested(_) => "policy.exit_plan_requested",
            RoderEvent::PolicyExitPlanResolved(_) => "policy.exit_plan_resolved",
            RoderEvent::ToolCallStarted(_) => "tool.call_started",
            RoderEvent::ToolCallCompleted(_) => "tool.call_completed",
            RoderEvent::ToolOutputDelta(_) => "tool.output_delta",
            RoderEvent::ToolOutputTruncated(_) => "tool.output_truncated",
            RoderEvent::SubagentStarted(_) => "subagent.started",
            RoderEvent::SubagentMessage(_) => "subagent.message",
            RoderEvent::SubagentToolCall(_) => "subagent.tool_call",
            RoderEvent::SubagentCompleted(_) => "subagent.completed",
            RoderEvent::SubagentFailed(_) => "subagent.failed",
            RoderEvent::SubagentTraceCreated(_) => "turn/subagentTraceCreated",
            RoderEvent::SubagentTraceDelta(_) => "turn/subagentTraceDelta",
            RoderEvent::SubagentTraceStatusChanged(_) => "turn/subagentTraceStatusChanged",
            RoderEvent::SubagentTraceCompleted(_) => "turn/subagentTraceCompleted",
            RoderEvent::SubagentTraceFailed(_) => "turn/subagentTraceFailed",
            RoderEvent::PlanReviewCreated(_) => "plan/reviewCreated",
            RoderEvent::PlanReviewStatusChanged(_) => "plan/reviewStatusChanged",
            RoderEvent::PlanReviewCommentAdded(_) => "plan/reviewCommentAdded",
            RoderEvent::PlanReviewRewritten(_) => "plan/reviewRewritten",
            RoderEvent::PlanReviewApproved(_) => "plan/reviewApproved",
            RoderEvent::PlanReviewRejected(_) => "plan/reviewRejected",
            RoderEvent::HunkRecorded(_) => "hunk/recorded",
            RoderEvent::WorkspaceChangeObserved(_) => "workspace/changeObserved",
            RoderEvent::HunkRollbackRequested(_) => "hunk/rollbackRequested",
            RoderEvent::HunkRollbackCompleted(_) => "hunk/rollbackCompleted",
            RoderEvent::WorkflowImportsDetected(_) => "workflow/importsDetected",
            RoderEvent::WorkflowImportPreviewed(_) => "workflow/importPreviewed",
            RoderEvent::WorkflowImportEnabled(_) => "workflow/importEnabled",
            RoderEvent::WorkflowImportDisabled(_) => "workflow/importDisabled",
            RoderEvent::WorkflowImportStale(_) => "workflow/importStale",
            RoderEvent::WorkflowImportFailed(_) => "workflow/importFailed",
            RoderEvent::WorkflowRunDrafted(_) => "workflows/drafted",
            RoderEvent::WorkflowApprovalRequested(_) => "workflows/approvalRequested",
            RoderEvent::WorkflowRunApproved(_) => "workflows/approved",
            RoderEvent::WorkflowRunDenied(_) => "workflows/denied",
            RoderEvent::WorkflowRunQueued(_) => "workflows/queued",
            RoderEvent::WorkflowRunStarted(_) => "workflows/started",
            RoderEvent::WorkflowPhaseStarted(_) => "workflows/phaseStarted",
            RoderEvent::WorkflowPhaseCompleted(_) => "workflows/phaseCompleted",
            RoderEvent::WorkflowAgentQueued(_) => "workflows/agentQueued",
            RoderEvent::WorkflowAgentStarted(_) => "workflows/agentStarted",
            RoderEvent::WorkflowAgentCompleted(_) => "workflows/agentCompleted",
            RoderEvent::WorkflowAgentFailed(_) => "workflows/agentFailed",
            RoderEvent::WorkflowOutputRecorded(_) => "workflows/outputRecorded",
            RoderEvent::WorkflowCheckpointRecorded(_) => "workflows/checkpointRecorded",
            RoderEvent::WorkflowRunPaused(_) => "workflows/paused",
            RoderEvent::WorkflowRunResumed(_) => "workflows/resumed",
            RoderEvent::WorkflowRunStopped(_) => "workflows/stopped",
            RoderEvent::WorkflowRunCompleted(_) => "workflows/completed",
            RoderEvent::WorkflowRunFailed(_) => "workflows/failed",
            RoderEvent::MediaArtifactCreated(_) => "media/artifactCreated",
            RoderEvent::MediaArtifactUpdated(_) => "media/artifactUpdated",
            RoderEvent::MediaArtifactDeleted(_) => "media/artifactDeleted",
            RoderEvent::MediaPreviewReady(_) => "media/previewReady",
            RoderEvent::ContextArtifactCreated(_) => "artifact/created",
            RoderEvent::ContextArtifactAppended(_) => "artifact/appended",
            RoderEvent::ContextArtifactCapped(_) => "artifact/capped",
            RoderEvent::ContextArtifactDeleted(_) => "artifact/deleted",
            RoderEvent::ContextArtifactRetentionExpired(_) => "artifact/retentionExpired",
            RoderEvent::DiscoveryCatalogBuilt(_) => "discovery/catalogBuilt",
            RoderEvent::DiscoveryItemUpdated(_) => "discovery/itemUpdated",
            RoderEvent::DiscoveryAuthRequired(_) => "discovery/authRequired",
            RoderEvent::DiscoveryItemRead(_) => "discovery/itemRead",
            RoderEvent::DiscoveryItemPromoted(_) => "discovery/itemPromoted",
            RoderEvent::DiscoveryPromotionReused(_) => "discovery/promotionReused",
            RoderEvent::DiscoveryWarmCacheHit(_) => "discovery/warmCacheHit",
            RoderEvent::DiscoveryPromotionExpired(_) => "discovery/promotionExpired",
            RoderEvent::RetrievalRoutePlanned(_) => "retrieval/routePlanned",
            RoderEvent::RetrievalRouteAccepted(_) => "retrieval/routeAccepted",
            RoderEvent::RetrievalRouteIgnored(_) => "retrieval/routeIgnored",
            RoderEvent::RetrievalRouteFailed(_) => "retrieval/routeFailed",
            RoderEvent::RetrievalResultUsed(_) => "retrieval/resultUsed",
            RoderEvent::RetrievalDiscoveryItemPromoted(_) => "retrieval/discoveryItemPromoted",
            RoderEvent::RetrievalPromotionSkipped(_) => "retrieval/promotionSkipped",
            RoderEvent::MemorySaved(_) => "memory/saved",
            RoderEvent::MemoryUpdated(_) => "memory/updated",
            RoderEvent::MemoryDeleted(_) => "memory/deleted",
            RoderEvent::MemoryQueried(_) => "memory/queried",
            RoderEvent::MemoryRecallReady(_) => "memory/recallReady",
            RoderEvent::MemoryReembedQueued(_) => "memory/reembedQueued",
            RoderEvent::MemoryProviderChanged(_) => "memory/providerChanged",
            RoderEvent::MemoryObservationRecorded(_) => "memory/observationRecorded",
            RoderEvent::KnowledgeSaved(_) => "knowledge/saved",
            RoderEvent::KnowledgeUpdated(_) => "knowledge/updated",
            RoderEvent::KnowledgeArchived(_) => "knowledge/archived",
            RoderEvent::KnowledgeLinked(_) => "knowledge/linked",
            RoderEvent::RemoteServerStarted(_) => "remote/serverStarted",
            RoderEvent::RemoteServerStopped(_) => "remote/serverStopped",
            RoderEvent::RemoteAuthFailed(_) => "remote/authFailed",
            RoderEvent::RemoteClientConnected(_) => "remote/clientConnected",
            RoderEvent::RemoteClientDisconnected(_) => "remote/clientDisconnected",
            RoderEvent::ThreadGoalUpdated(_) => "thread/goal/updated",
            RoderEvent::ThreadGoalCleared(_) => "thread/goal/cleared",
            RoderEvent::RoadmapChanged(_) => "roadmap.changed",
            RoderEvent::AutomationCreated(_) => "automations/created",
            RoderEvent::AutomationUpdated(_) => "automations/updated",
            RoderEvent::AutomationDeleted(_) => "automations/deleted",
            RoderEvent::AutomationDue(_) => "automations/due",
            RoderEvent::AutomationLeased(_) => "automations/leased",
            RoderEvent::AutomationQueued(_) => "automations/queued",
            RoderEvent::AutomationStarted(_) => "automations/started",
            RoderEvent::AutomationCompleted(_) => "automations/completed",
            RoderEvent::AutomationFailed(_) => "automations/failed",
            RoderEvent::AutomationSkipped(_) => "automations/skipped",
            RoderEvent::AutomationLeaseExpired(_) => "automations/leaseExpired",
            RoderEvent::SkillsCatalogLoaded(_) => "skills/catalogLoaded",
            RoderEvent::SkillConfigApplied(_) => "skills/configApplied",
            RoderEvent::SkillActivationResolved(_) => "skills/activationResolved",
            RoderEvent::SkillIndexRendered(_) => "skills/indexRendered",
            RoderEvent::SkillInvoked(_) => "skills/invoked",
            RoderEvent::SkillAutoActivated(_) => "skills/autoActivated",
            RoderEvent::SkillSkipped(_) => "skills/skipped",
            RoderEvent::TaskStarted(_) => "task.started",
            RoderEvent::TaskOutput(_) => "task.output",
            RoderEvent::TaskCompleted(_) => "task.completed",
            RoderEvent::TaskFailed(_) => "task.failed",
            RoderEvent::TaskCancelled(_) => "task.cancelled",
            RoderEvent::ProcessStarted(_) => "process.started",
            RoderEvent::ProcessOutput(_) => "process.output",
            RoderEvent::ProcessExited(_) => "process.exited",
            RoderEvent::ProcessStopping(_) => "process.stopping",
            RoderEvent::ProcessStopped(_) => "process.stopped",
            RoderEvent::ProcessFailed(_) => "process.failed",
            RoderEvent::FileChangePreviewReady(_) => "file.change_preview_ready",
            RoderEvent::PatchProgress(_) => "patch/progress",
            RoderEvent::FileChanged(_) => "file.changed",
            RoderEvent::TranscriptItemAppended(_) => "turn.transcript_item_appended",
            RoderEvent::TurnCompleted(_) => "turn.completed",
            RoderEvent::TurnFailed(_) => "turn.failed",
            RoderEvent::TurnPartialResult(_) => "turn.partial_result",
            RoderEvent::TurnDeadlineExceeded(_) => "turn.deadline_exceeded",
            RoderEvent::TurnLifecycleUpdated(_) => "turn.lifecycle_updated",
            RoderEvent::TurnInterrupted(_) => "turn.interrupted",
            RoderEvent::TurnSteered(_) => "turn.steered",
            RoderEvent::RunnerLifecycle(_) => "runner.lifecycle",
            RoderEvent::TeamStarted(_) => "team.started",
            RoderEvent::TeamMemberStarted(_) => "team.member_started",
            RoderEvent::TeamMemberStatusChanged(_) => "team.member_status_changed",
            RoderEvent::TeamMemberMessageDelta(_) => "team.member_message_delta",
            RoderEvent::TeamMemberCompleted(_) => "team.member_completed",
            RoderEvent::TeamDisplayModeChanged(_) => "team.display_mode_changed",
            RoderEvent::TeamTaskChanged(_) => "team.task_changed",
            RoderEvent::TeamCleanupCompleted(_) => "team.cleanup_completed",
            RoderEvent::ReviewStarted(_) => "review.started",
            RoderEvent::ReviewCompleted(_) => "review.completed",
            RoderEvent::ReviewFailed(_) => "review.failed",
            RoderEvent::ReviewPublished(_) => "review.published",
        }
    }

    pub fn source(&self) -> EventSource {
        match self {
            RoderEvent::InferenceEventReceived(_) | RoderEvent::InferenceStarted(_) => {
                EventSource::Provider
            }
            RoderEvent::InferenceRoutingDecision(_) => EventSource::Core,
            RoderEvent::ReliabilityRetryRecorded(_) => EventSource::Provider,
            RoderEvent::ReliabilityFailureRecorded(_)
            | RoderEvent::ReliabilityLimitRecorded(_)
            | RoderEvent::ReliabilityMetricRecorded(_) => EventSource::Core,
            RoderEvent::ToolCallRequested(_)
            | RoderEvent::ToolCallValidationRecorded(_)
            | RoderEvent::ToolCallStarted(_)
            | RoderEvent::ToolCallCompleted(_) => EventSource::Tool,
            RoderEvent::ToolOutputDelta(_) => EventSource::Tool,
            RoderEvent::SubagentStarted(_)
            | RoderEvent::SubagentMessage(_)
            | RoderEvent::SubagentToolCall(_)
            | RoderEvent::SubagentCompleted(_)
            | RoderEvent::SubagentFailed(_)
            | RoderEvent::SubagentTraceCreated(_)
            | RoderEvent::SubagentTraceDelta(_)
            | RoderEvent::SubagentTraceStatusChanged(_)
            | RoderEvent::SubagentTraceCompleted(_)
            | RoderEvent::SubagentTraceFailed(_)
            | RoderEvent::PlanReviewCreated(_)
            | RoderEvent::PlanReviewStatusChanged(_)
            | RoderEvent::PlanReviewCommentAdded(_)
            | RoderEvent::PlanReviewRewritten(_)
            | RoderEvent::PlanReviewApproved(_)
            | RoderEvent::PlanReviewRejected(_)
            | RoderEvent::HunkRecorded(_)
            | RoderEvent::WorkspaceChangeObserved(_)
            | RoderEvent::HunkRollbackRequested(_)
            | RoderEvent::HunkRollbackCompleted(_)
            | RoderEvent::WorkflowImportsDetected(_)
            | RoderEvent::WorkflowImportPreviewed(_)
            | RoderEvent::WorkflowImportEnabled(_)
            | RoderEvent::WorkflowImportDisabled(_)
            | RoderEvent::WorkflowImportStale(_)
            | RoderEvent::WorkflowImportFailed(_)
            | RoderEvent::MediaArtifactCreated(_)
            | RoderEvent::MediaArtifactUpdated(_)
            | RoderEvent::MediaArtifactDeleted(_)
            | RoderEvent::MediaPreviewReady(_)
            | RoderEvent::ContextArtifactCreated(_)
            | RoderEvent::ContextArtifactAppended(_)
            | RoderEvent::ContextArtifactCapped(_)
            | RoderEvent::ContextArtifactDeleted(_)
            | RoderEvent::ContextArtifactRetentionExpired(_)
            | RoderEvent::DiscoveryCatalogBuilt(_)
            | RoderEvent::DiscoveryItemUpdated(_)
            | RoderEvent::DiscoveryAuthRequired(_)
            | RoderEvent::DiscoveryItemRead(_)
            | RoderEvent::DiscoveryItemPromoted(_)
            | RoderEvent::DiscoveryPromotionReused(_)
            | RoderEvent::DiscoveryWarmCacheHit(_)
            | RoderEvent::DiscoveryPromotionExpired(_)
            | RoderEvent::RetrievalRoutePlanned(_)
            | RoderEvent::RetrievalRouteAccepted(_)
            | RoderEvent::RetrievalRouteIgnored(_)
            | RoderEvent::RetrievalRouteFailed(_)
            | RoderEvent::RetrievalResultUsed(_)
            | RoderEvent::RetrievalDiscoveryItemPromoted(_)
            | RoderEvent::RetrievalPromotionSkipped(_)
            | RoderEvent::MemorySaved(_)
            | RoderEvent::MemoryUpdated(_)
            | RoderEvent::MemoryDeleted(_)
            | RoderEvent::MemoryQueried(_)
            | RoderEvent::MemoryRecallReady(_)
            | RoderEvent::MemoryReembedQueued(_)
            | RoderEvent::MemoryProviderChanged(_)
            | RoderEvent::MemoryObservationRecorded(_)
            | RoderEvent::TaskStarted(_)
            | RoderEvent::TaskOutput(_)
            | RoderEvent::TaskCompleted(_)
            | RoderEvent::TaskFailed(_)
            | RoderEvent::TaskCancelled(_)
            | RoderEvent::ProcessStarted(_)
            | RoderEvent::ProcessOutput(_)
            | RoderEvent::ProcessExited(_)
            | RoderEvent::ProcessStopping(_)
            | RoderEvent::ProcessStopped(_)
            | RoderEvent::ProcessFailed(_) => EventSource::Extension,
            RoderEvent::RemoteServerStarted(_)
            | RoderEvent::RemoteServerStopped(_)
            | RoderEvent::RemoteAuthFailed(_)
            | RoderEvent::RemoteClientConnected(_)
            | RoderEvent::RemoteClientDisconnected(_) => EventSource::AppServer,
            RoderEvent::RoadmapChanged(_)
            | RoderEvent::ThreadGoalUpdated(_)
            | RoderEvent::ThreadGoalCleared(_)
            | RoderEvent::AutomationCreated(_)
            | RoderEvent::AutomationUpdated(_)
            | RoderEvent::AutomationDeleted(_)
            | RoderEvent::AutomationDue(_)
            | RoderEvent::AutomationLeased(_)
            | RoderEvent::AutomationQueued(_)
            | RoderEvent::AutomationStarted(_)
            | RoderEvent::AutomationCompleted(_)
            | RoderEvent::AutomationFailed(_)
            | RoderEvent::AutomationSkipped(_)
            | RoderEvent::AutomationLeaseExpired(_)
            | RoderEvent::SkillsCatalogLoaded(_)
            | RoderEvent::SkillConfigApplied(_)
            | RoderEvent::SkillActivationResolved(_)
            | RoderEvent::SkillIndexRendered(_)
            | RoderEvent::SkillInvoked(_)
            | RoderEvent::SkillAutoActivated(_)
            | RoderEvent::SkillSkipped(_) => EventSource::Core,
            RoderEvent::FileChangePreviewReady(_) | RoderEvent::PatchProgress(_) => {
                EventSource::Tool
            }
            RoderEvent::UserInputRequested(_)
            | RoderEvent::UserInputResolved(_)
            | RoderEvent::TaskLedgerUpdated(_)
            | RoderEvent::TurnPartialResult(_)
            | RoderEvent::TurnDeadlineExceeded(_)
            | RoderEvent::TurnLifecycleUpdated(_)
            | RoderEvent::VerificationRequired(_)
            | RoderEvent::VerificationCompleted(_)
            | RoderEvent::VerificationSkipped(_) => EventSource::Core,
            RoderEvent::ExtensionRegistered(_)
            | RoderEvent::BackendUiUpdated(_)
            | RoderEvent::BackendModelUpdated(_)
            | RoderEvent::BackendQueueUpdated(_) => EventSource::Extension,
            RoderEvent::RunnerLifecycle(_) => EventSource::Extension,
            RoderEvent::TeamStarted(_)
            | RoderEvent::TeamMemberStarted(_)
            | RoderEvent::TeamMemberStatusChanged(_)
            | RoderEvent::TeamMemberMessageDelta(_)
            | RoderEvent::TeamMemberCompleted(_)
            | RoderEvent::TeamDisplayModeChanged(_)
            | RoderEvent::TeamTaskChanged(_)
            | RoderEvent::TeamCleanupCompleted(_) => EventSource::Core,
            RoderEvent::ReviewStarted(_)
            | RoderEvent::ReviewCompleted(_)
            | RoderEvent::ReviewFailed(_) => EventSource::Core,
            RoderEvent::ReviewPublished(_) => EventSource::Extension,
            _ => EventSource::Core,
        }
    }
}
