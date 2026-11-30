use super::{RoderEvent, ThreadId, TurnId};

impl RoderEvent {
    pub fn thread_id(&self) -> Option<&ThreadId> {
        match self {
            RoderEvent::ExtensionEventEmitted(_) | RoderEvent::EventSinkFailed(_) => None,
            RoderEvent::ThreadCreated(e) => Some(&e.thread_id),
            RoderEvent::ThreadLoaded(e) => Some(&e.thread_id),
            RoderEvent::ThreadForkRequested(e) => Some(&e.parent_thread_id),
            RoderEvent::ThreadForked(e) => Some(&e.child_thread_id),
            RoderEvent::ThreadForkFailed(e) => Some(&e.parent_thread_id),
            RoderEvent::ThreadForkRemoved(e) => Some(&e.thread_id),
            RoderEvent::TurnStarted(e) => Some(&e.thread_id),
            RoderEvent::ContextAssemblyStarted(e) => Some(&e.thread_id),
            RoderEvent::ContextBlockAdded(e) => Some(&e.thread_id),
            RoderEvent::ContextAssemblyCompleted(e) => Some(&e.thread_id),
            RoderEvent::ContextEntrypointCandidatesInjected(e) => Some(&e.thread_id),
            RoderEvent::ContextCompactionStarted(e) => Some(&e.thread_id),
            RoderEvent::ContextCompactionRecorded(e) => Some(&e.thread_id),
            RoderEvent::ContextCompactionSkipped(e) => Some(&e.thread_id),
            RoderEvent::InferenceRoutingDecision(e) => Some(&e.thread_id),
            RoderEvent::InferenceStarted(e) => Some(&e.thread_id),
            RoderEvent::InferenceEventReceived(e) => Some(&e.thread_id),
            RoderEvent::ToolCallRequested(e) => Some(&e.thread_id),
            RoderEvent::HookRunRecorded(e) => Some(&e.thread_id),
            RoderEvent::ToolCallValidationRecorded(e) => Some(&e.thread_id),
            RoderEvent::ReliabilityFailureRecorded(e) => Some(&e.context.thread_id),
            RoderEvent::ReliabilityRetryRecorded(e) => Some(&e.context.thread_id),
            RoderEvent::ReliabilityLimitRecorded(e) => Some(&e.context.thread_id),
            RoderEvent::ReliabilityMetricRecorded(e) => Some(&e.context.thread_id),
            RoderEvent::CodeIndexingStarted(e) => e.context.thread_id.as_ref(),
            RoderEvent::CodeIndexChunked(e) => e.context.thread_id.as_ref(),
            RoderEvent::CodeIndexEmbedded(e) => e.context.thread_id.as_ref(),
            RoderEvent::CodeIndexReady(_) => None,
            RoderEvent::CodeIndexStale(e) => e.context.thread_id.as_ref(),
            RoderEvent::CodeIndexFailed(e) => e.context.thread_id.as_ref(),
            RoderEvent::CodeIndexProofFilteredResultDropped(e) => e.context.thread_id.as_ref(),
            RoderEvent::ApprovalRequested(e) => Some(&e.thread_id),
            RoderEvent::ApprovalResolved(e) => Some(&e.thread_id),
            RoderEvent::ExternalToolCallRequested(e) => Some(&e.thread_id),
            RoderEvent::ExternalToolCallResolved(e) => Some(&e.thread_id),
            RoderEvent::UserInputRequested(e) => Some(&e.thread_id),
            RoderEvent::UserInputResolved(e) => Some(&e.thread_id),
            RoderEvent::BackendUiUpdated(e) => Some(&e.thread_id),
            RoderEvent::BackendQueueUpdated(e) => Some(&e.thread_id),
            RoderEvent::BackendModelUpdated(e) => Some(&e.thread_id),
            RoderEvent::TaskLedgerUpdated(e) => Some(&e.thread_id),
            RoderEvent::VerificationRequired(e) => Some(&e.thread_id),
            RoderEvent::VerificationCompleted(e) => Some(&e.thread_id),
            RoderEvent::VerificationSkipped(e) => Some(&e.thread_id),
            RoderEvent::PolicyDecisionRecorded(e) => Some(&e.thread_id),
            RoderEvent::PolicyBypassActive(e) => Some(&e.thread_id),
            RoderEvent::PolicyModeChanged(e) => Some(&e.thread_id),
            RoderEvent::AgentSwarmModeChanged(e) => Some(&e.thread_id),
            RoderEvent::AgentSwarmStarted(e) => Some(&e.thread_id),
            RoderEvent::AgentSwarmProgress(e) => Some(&e.thread_id),
            RoderEvent::AgentSwarmCompleted(e) => Some(&e.thread_id),
            RoderEvent::UltraModeChanged(e) => Some(&e.thread_id),
            RoderEvent::PolicyExitPlanRequested(e) => Some(&e.thread_id),
            RoderEvent::PolicyExitPlanResolved(e) => Some(&e.thread_id),
            RoderEvent::ToolCallStarted(e) => Some(&e.thread_id),
            RoderEvent::ToolCallCompleted(e) => Some(&e.thread_id),
            RoderEvent::ToolOutputDelta(e) => Some(&e.thread_id),
            RoderEvent::ToolOutputTruncated(e) => Some(&e.thread_id),
            RoderEvent::SubagentStarted(e) => Some(&e.thread_id),
            RoderEvent::SubagentMessage(e) => Some(&e.thread_id),
            RoderEvent::SubagentToolCall(e) => Some(&e.thread_id),
            RoderEvent::SubagentCompleted(e) => Some(&e.thread_id),
            RoderEvent::SubagentFailed(e) => Some(&e.thread_id),
            RoderEvent::SubagentTraceCreated(e) => Some(&e.summary.parent.thread_id),
            RoderEvent::SubagentTraceDelta(e) => Some(&e.delta.parent.thread_id),
            RoderEvent::SubagentTraceStatusChanged(e) => Some(&e.parent.thread_id),
            RoderEvent::SubagentTraceCompleted(e) => Some(&e.summary.parent.thread_id),
            RoderEvent::SubagentTraceFailed(e) => Some(&e.summary.parent.thread_id),
            RoderEvent::PlanReviewCreated(e) => Some(&e.review.thread_id),
            RoderEvent::PlanReviewStatusChanged(e) => Some(&e.thread_id),
            RoderEvent::PlanReviewCommentAdded(e) => Some(&e.thread_id),
            RoderEvent::PlanReviewRewritten(e) => Some(&e.thread_id),
            RoderEvent::PlanReviewApproved(e) => Some(&e.thread_id),
            RoderEvent::PlanReviewRejected(e) => Some(&e.thread_id),
            RoderEvent::HunkRecorded(e) => Some(&e.hunk.thread_id),
            RoderEvent::WorkspaceChangeObserved(e) => Some(&e.change.thread_id),
            RoderEvent::HunkRollbackRequested(e) => Some(&e.thread_id),
            RoderEvent::HunkRollbackCompleted(e) => Some(&e.thread_id),
            RoderEvent::MediaArtifactCreated(e) => Some(&e.thread_id),
            RoderEvent::MediaArtifactUpdated(e) => Some(&e.thread_id),
            RoderEvent::MediaPreviewReady(e) => Some(&e.thread_id),
            RoderEvent::ContextArtifactCreated(e) => Some(&e.thread_id),
            RoderEvent::ContextArtifactAppended(e) => Some(&e.thread_id),
            RoderEvent::ContextArtifactCapped(e) => Some(&e.thread_id),
            RoderEvent::ContextArtifactDeleted(e) => Some(&e.thread_id),
            RoderEvent::ContextArtifactRetentionExpired(e) => Some(&e.thread_id),
            RoderEvent::DiscoveryItemRead(e) => Some(&e.thread_id),
            RoderEvent::DiscoveryItemPromoted(e) => Some(&e.record.thread_id),
            RoderEvent::DiscoveryPromotionReused(e) => Some(&e.record.thread_id),
            RoderEvent::DiscoveryWarmCacheHit(e) => Some(&e.record.thread_id),
            RoderEvent::DiscoveryPromotionExpired(e) => Some(&e.record.thread_id),
            RoderEvent::RetrievalRoutePlanned(e) => Some(&e.plan.thread_id),
            RoderEvent::RetrievalRouteAccepted(e) => Some(&e.thread_id),
            RoderEvent::RetrievalRouteIgnored(e) => Some(&e.thread_id),
            RoderEvent::RetrievalRouteFailed(e) => Some(&e.thread_id),
            RoderEvent::RetrievalResultUsed(e) => Some(&e.thread_id),
            RoderEvent::RetrievalDiscoveryItemPromoted(e) => Some(&e.thread_id),
            RoderEvent::RetrievalPromotionSkipped(e) => Some(&e.thread_id),
            RoderEvent::MemoryRecallReady(e) => Some(&e.thread_id),
            RoderEvent::MemoryObservationRecorded(e) => Some(&e.thread_id),
            RoderEvent::TaskStarted(e) => e.thread_id.as_ref(),
            RoderEvent::TaskOutput(e) => e.thread_id.as_ref(),
            RoderEvent::TaskCompleted(e) => e.thread_id.as_ref(),
            RoderEvent::TaskFailed(e) => e.thread_id.as_ref(),
            RoderEvent::TaskCancelled(e) => e.thread_id.as_ref(),
            RoderEvent::FileChangePreviewReady(e) => Some(&e.thread_id),
            RoderEvent::PatchProgress(e) => Some(&e.thread_id),
            RoderEvent::FileChanged(e) => Some(&e.thread_id),
            RoderEvent::TranscriptItemAppended(e) => Some(&e.thread_id),
            RoderEvent::TurnCompleted(e) => Some(&e.thread_id),
            RoderEvent::TurnFailed(e) => Some(&e.thread_id),
            RoderEvent::TurnPartialResult(e) => Some(&e.thread_id),
            RoderEvent::TurnDeadlineExceeded(e) => Some(&e.thread_id),
            RoderEvent::TurnLifecycleUpdated(e) => Some(&e.thread_id),
            RoderEvent::TurnInterrupted(e) => Some(&e.thread_id),
            RoderEvent::TurnSteered(e) => Some(&e.thread_id),
            RoderEvent::ThreadGoalUpdated(e) => Some(&e.thread_id),
            RoderEvent::ThreadGoalCleared(e) => Some(&e.thread_id),
            RoderEvent::TeamStarted(e) => Some(&e.lead_thread_id),
            RoderEvent::TeamMemberStarted(e) => Some(&e.member.thread_id),
            RoderEvent::TeamMemberStatusChanged(e) => Some(&e.member_thread_id),
            RoderEvent::TeamMemberMessageDelta(e) => Some(&e.member_thread_id),
            RoderEvent::TeamMemberCompleted(e) => Some(&e.member_thread_id),
            RoderEvent::SkillActivationResolved(e) => Some(&e.thread_id),
            RoderEvent::SkillIndexRendered(e) => Some(&e.thread_id),
            RoderEvent::SkillInvoked(e) => Some(&e.thread_id),
            RoderEvent::SkillAutoActivated(e) => Some(&e.thread_id),
            RoderEvent::SkillSkipped(e) => Some(&e.thread_id),
            RoderEvent::RuntimeStarted(_)
            | RoderEvent::ExtensionRegistered(_)
            | RoderEvent::WorkflowImportsDetected(_)
            | RoderEvent::WorkflowImportPreviewed(_)
            | RoderEvent::WorkflowImportEnabled(_)
            | RoderEvent::WorkflowImportDisabled(_)
            | RoderEvent::WorkflowImportStale(_)
            | RoderEvent::WorkflowImportFailed(_)
            | RoderEvent::MediaArtifactDeleted(_)
            | RoderEvent::DiscoveryCatalogBuilt(_)
            | RoderEvent::DiscoveryItemUpdated(_)
            | RoderEvent::DiscoveryAuthRequired(_)
            | RoderEvent::MemorySaved(_)
            | RoderEvent::MemoryUpdated(_)
            | RoderEvent::MemoryDeleted(_)
            | RoderEvent::MemoryQueried(_)
            | RoderEvent::MemoryReembedQueued(_)
            | RoderEvent::MemoryProviderChanged(_)
            | RoderEvent::KnowledgeSaved(_)
            | RoderEvent::KnowledgeUpdated(_)
            | RoderEvent::KnowledgeArchived(_)
            | RoderEvent::KnowledgeLinked(_)
            | RoderEvent::RemoteServerStarted(_)
            | RoderEvent::RemoteServerStopped(_)
            | RoderEvent::RemoteAuthFailed(_)
            | RoderEvent::RemoteClientConnected(_)
            | RoderEvent::RemoteClientDisconnected(_)
            | RoderEvent::RoadmapChanged(_)
            | RoderEvent::AutomationCreated(_)
            | RoderEvent::AutomationUpdated(_)
            | RoderEvent::AutomationDeleted(_)
            | RoderEvent::AutomationDue(_)
            | RoderEvent::AutomationLeased(_)
            | RoderEvent::AutomationQueued(_)
            | RoderEvent::AutomationSkipped(_)
            | RoderEvent::AutomationLeaseExpired(_)
            | RoderEvent::SkillsCatalogLoaded(_)
            | RoderEvent::SkillConfigApplied(_)
            | RoderEvent::RunnerLifecycle(_)
            | RoderEvent::TeamDisplayModeChanged(_)
            | RoderEvent::TeamTaskChanged(_)
            | RoderEvent::TeamCleanupCompleted(_) => None,
            RoderEvent::ProcessStarted(e) => e.process.thread_id.as_ref(),
            RoderEvent::ProcessOutput(e) => e.thread_id.as_ref(),
            RoderEvent::ProcessExited(e) => e.process.thread_id.as_ref(),
            RoderEvent::ProcessStopping(_) => None,
            RoderEvent::ProcessStopped(e) => e.process.thread_id.as_ref(),
            RoderEvent::ProcessFailed(e) => e.process.thread_id.as_ref(),
            RoderEvent::AutomationStarted(e) => e.run.thread_id.as_ref(),
            RoderEvent::AutomationCompleted(e) => e.run.thread_id.as_ref(),
            RoderEvent::AutomationFailed(e) => e.run.thread_id.as_ref(),
            RoderEvent::WorkflowRunDrafted(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowApprovalRequested(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowRunApproved(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowRunDenied(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowRunQueued(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowRunStarted(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowPhaseStarted(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowPhaseCompleted(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowAgentQueued(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowAgentStarted(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowAgentCompleted(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowAgentFailed(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowOutputRecorded(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowCheckpointRecorded(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowRunPaused(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowRunResumed(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowRunStopped(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowRunCompleted(e) => e.thread_id.as_ref(),
            RoderEvent::WorkflowRunFailed(e) => e.thread_id.as_ref(),
            RoderEvent::ReviewStarted(e) => Some(&e.thread_id),
            RoderEvent::ReviewCompleted(e) => Some(&e.thread_id),
            RoderEvent::ReviewFailed(e) => Some(&e.thread_id),
            RoderEvent::ReviewPublished(e) => e.thread_id.as_ref(),
        }
    }

    pub fn turn_id(&self) -> Option<&TurnId> {
        match self {
            RoderEvent::ExtensionEventEmitted(_) | RoderEvent::EventSinkFailed(_) => None,
            RoderEvent::ThreadForkRequested(_)
            | RoderEvent::ThreadForked(_)
            | RoderEvent::ThreadForkFailed(_)
            | RoderEvent::ThreadForkRemoved(_) => None,
            RoderEvent::TurnStarted(e) => Some(&e.turn_id),
            RoderEvent::ContextAssemblyStarted(e) => Some(&e.turn_id),
            RoderEvent::ContextBlockAdded(e) => Some(&e.turn_id),
            RoderEvent::ContextAssemblyCompleted(e) => Some(&e.turn_id),
            RoderEvent::ContextEntrypointCandidatesInjected(e) => Some(&e.turn_id),
            RoderEvent::ContextCompactionStarted(e) => Some(&e.turn_id),
            RoderEvent::ContextCompactionRecorded(e) => Some(&e.turn_id),
            RoderEvent::ContextCompactionSkipped(e) => Some(&e.turn_id),
            RoderEvent::InferenceRoutingDecision(e) => Some(&e.turn_id),
            RoderEvent::InferenceStarted(e) => Some(&e.turn_id),
            RoderEvent::InferenceEventReceived(e) => Some(&e.turn_id),
            RoderEvent::ToolCallRequested(e) => Some(&e.turn_id),
            RoderEvent::HookRunRecorded(e) => Some(&e.turn_id),
            RoderEvent::ToolCallValidationRecorded(e) => Some(&e.turn_id),
            RoderEvent::ReliabilityFailureRecorded(e) => Some(&e.context.turn_id),
            RoderEvent::ReliabilityRetryRecorded(e) => Some(&e.context.turn_id),
            RoderEvent::ReliabilityLimitRecorded(e) => Some(&e.context.turn_id),
            RoderEvent::ReliabilityMetricRecorded(e) => Some(&e.context.turn_id),
            RoderEvent::CodeIndexingStarted(e) => e.context.turn_id.as_ref(),
            RoderEvent::CodeIndexChunked(e) => e.context.turn_id.as_ref(),
            RoderEvent::CodeIndexEmbedded(e) => e.context.turn_id.as_ref(),
            RoderEvent::CodeIndexReady(_) => None,
            RoderEvent::CodeIndexStale(e) => e.context.turn_id.as_ref(),
            RoderEvent::CodeIndexFailed(e) => e.context.turn_id.as_ref(),
            RoderEvent::CodeIndexProofFilteredResultDropped(e) => e.context.turn_id.as_ref(),
            RoderEvent::ApprovalRequested(e) => Some(&e.turn_id),
            RoderEvent::ApprovalResolved(e) => Some(&e.turn_id),
            RoderEvent::ExternalToolCallRequested(e) => Some(&e.turn_id),
            RoderEvent::ExternalToolCallResolved(e) => Some(&e.turn_id),
            RoderEvent::UserInputRequested(e) => Some(&e.turn_id),
            RoderEvent::UserInputResolved(e) => Some(&e.turn_id),
            RoderEvent::BackendUiUpdated(e) => e.turn_id.as_ref(),
            RoderEvent::BackendQueueUpdated(e) => Some(&e.turn_id),
            RoderEvent::BackendModelUpdated(e) => e.turn_id.as_ref(),
            RoderEvent::TaskLedgerUpdated(e) => Some(&e.turn_id),
            RoderEvent::VerificationRequired(e) => Some(&e.turn_id),
            RoderEvent::VerificationCompleted(e) => Some(&e.turn_id),
            RoderEvent::VerificationSkipped(e) => Some(&e.turn_id),
            RoderEvent::PolicyDecisionRecorded(e) => Some(&e.turn_id),
            RoderEvent::PolicyBypassActive(e) => Some(&e.turn_id),
            RoderEvent::PolicyModeChanged(e) => e.turn_id.as_ref(),
            RoderEvent::AgentSwarmModeChanged(e) => e.turn_id.as_ref(),
            RoderEvent::AgentSwarmStarted(e) => Some(&e.turn_id),
            RoderEvent::AgentSwarmProgress(e) => Some(&e.turn_id),
            RoderEvent::AgentSwarmCompleted(e) => Some(&e.turn_id),
            RoderEvent::UltraModeChanged(e) => e.turn_id.as_ref(),
            RoderEvent::PolicyExitPlanRequested(e) => Some(&e.turn_id),
            RoderEvent::PolicyExitPlanResolved(e) => Some(&e.turn_id),
            RoderEvent::ToolCallStarted(e) => Some(&e.turn_id),
            RoderEvent::ToolCallCompleted(e) => Some(&e.turn_id),
            RoderEvent::ToolOutputDelta(e) => Some(&e.turn_id),
            RoderEvent::ToolOutputTruncated(e) => Some(&e.turn_id),
            RoderEvent::SubagentStarted(e) => Some(&e.turn_id),
            RoderEvent::SubagentMessage(e) => Some(&e.turn_id),
            RoderEvent::SubagentToolCall(e) => Some(&e.turn_id),
            RoderEvent::SubagentCompleted(e) => Some(&e.turn_id),
            RoderEvent::SubagentFailed(e) => Some(&e.turn_id),
            RoderEvent::SubagentTraceCreated(e) => Some(&e.summary.parent.turn_id),
            RoderEvent::SubagentTraceDelta(e) => Some(&e.delta.parent.turn_id),
            RoderEvent::SubagentTraceStatusChanged(e) => Some(&e.parent.turn_id),
            RoderEvent::SubagentTraceCompleted(e) => Some(&e.summary.parent.turn_id),
            RoderEvent::SubagentTraceFailed(e) => Some(&e.summary.parent.turn_id),
            RoderEvent::PlanReviewCreated(e) => Some(&e.review.turn_id),
            RoderEvent::PlanReviewStatusChanged(e) => Some(&e.turn_id),
            RoderEvent::PlanReviewCommentAdded(e) => Some(&e.turn_id),
            RoderEvent::PlanReviewRewritten(e) => Some(&e.turn_id),
            RoderEvent::PlanReviewApproved(e) => Some(&e.turn_id),
            RoderEvent::PlanReviewRejected(e) => Some(&e.turn_id),
            RoderEvent::HunkRecorded(e) => Some(&e.hunk.turn_id),
            RoderEvent::WorkspaceChangeObserved(e) => Some(&e.change.turn_id),
            RoderEvent::HunkRollbackRequested(e) => Some(&e.turn_id),
            RoderEvent::HunkRollbackCompleted(e) => Some(&e.turn_id),
            RoderEvent::MediaArtifactCreated(e) => Some(&e.turn_id),
            RoderEvent::MediaArtifactUpdated(e) => Some(&e.turn_id),
            RoderEvent::MediaPreviewReady(e) => Some(&e.turn_id),
            RoderEvent::ContextArtifactCreated(e) => Some(&e.turn_id),
            RoderEvent::ContextArtifactAppended(e) => Some(&e.turn_id),
            RoderEvent::ContextArtifactCapped(e) => Some(&e.turn_id),
            RoderEvent::DiscoveryItemRead(e) => Some(&e.turn_id),
            RoderEvent::DiscoveryItemPromoted(e) => e.record.turn_id.as_ref(),
            RoderEvent::DiscoveryPromotionReused(e) => e.record.turn_id.as_ref(),
            RoderEvent::DiscoveryWarmCacheHit(e) => e.record.turn_id.as_ref(),
            RoderEvent::DiscoveryPromotionExpired(e) => e.record.turn_id.as_ref(),
            RoderEvent::RetrievalRoutePlanned(e) => Some(&e.plan.turn_id),
            RoderEvent::RetrievalRouteAccepted(e) => Some(&e.turn_id),
            RoderEvent::RetrievalRouteIgnored(e) => Some(&e.turn_id),
            RoderEvent::RetrievalRouteFailed(e) => Some(&e.turn_id),
            RoderEvent::RetrievalResultUsed(e) => Some(&e.turn_id),
            RoderEvent::RetrievalDiscoveryItemPromoted(e) => Some(&e.turn_id),
            RoderEvent::RetrievalPromotionSkipped(e) => Some(&e.turn_id),
            RoderEvent::MemoryRecallReady(e) => Some(&e.turn_id),
            RoderEvent::MemoryObservationRecorded(e) => Some(&e.turn_id),
            RoderEvent::TaskStarted(e) => e.turn_id.as_ref(),
            RoderEvent::TaskOutput(e) => e.turn_id.as_ref(),
            RoderEvent::TaskCompleted(e) => e.turn_id.as_ref(),
            RoderEvent::TaskFailed(e) => e.turn_id.as_ref(),
            RoderEvent::TaskCancelled(e) => e.turn_id.as_ref(),
            RoderEvent::FileChangePreviewReady(e) => Some(&e.turn_id),
            RoderEvent::PatchProgress(e) => Some(&e.turn_id),
            RoderEvent::FileChanged(e) => Some(&e.turn_id),
            RoderEvent::TranscriptItemAppended(e) => Some(&e.turn_id),
            RoderEvent::TurnCompleted(e) => Some(&e.turn_id),
            RoderEvent::TurnFailed(e) => Some(&e.turn_id),
            RoderEvent::TurnPartialResult(e) => Some(&e.turn_id),
            RoderEvent::TurnDeadlineExceeded(e) => Some(&e.turn_id),
            RoderEvent::TurnLifecycleUpdated(e) => Some(&e.turn_id),
            RoderEvent::TurnInterrupted(e) => Some(&e.turn_id),
            RoderEvent::TurnSteered(e) => Some(&e.turn_id),
            RoderEvent::TeamMemberMessageDelta(e) => Some(&e.turn_id),
            RoderEvent::TeamMemberCompleted(e) => e.turn_id.as_ref(),
            RoderEvent::SkillActivationResolved(e) => Some(&e.turn_id),
            RoderEvent::SkillIndexRendered(e) => Some(&e.turn_id),
            RoderEvent::SkillInvoked(e) => Some(&e.turn_id),
            RoderEvent::SkillAutoActivated(e) => Some(&e.turn_id),
            RoderEvent::SkillSkipped(e) => Some(&e.turn_id),
            RoderEvent::RuntimeStarted(_)
            | RoderEvent::ExtensionRegistered(_)
            | RoderEvent::ThreadCreated(_)
            | RoderEvent::ThreadLoaded(_)
            | RoderEvent::WorkflowImportsDetected(_)
            | RoderEvent::WorkflowImportPreviewed(_)
            | RoderEvent::WorkflowImportEnabled(_)
            | RoderEvent::WorkflowImportDisabled(_)
            | RoderEvent::WorkflowImportStale(_)
            | RoderEvent::WorkflowImportFailed(_)
            | RoderEvent::MediaArtifactDeleted(_)
            | RoderEvent::ContextArtifactDeleted(_)
            | RoderEvent::ContextArtifactRetentionExpired(_)
            | RoderEvent::DiscoveryCatalogBuilt(_)
            | RoderEvent::DiscoveryItemUpdated(_)
            | RoderEvent::DiscoveryAuthRequired(_)
            | RoderEvent::MemorySaved(_)
            | RoderEvent::MemoryUpdated(_)
            | RoderEvent::MemoryDeleted(_)
            | RoderEvent::MemoryQueried(_)
            | RoderEvent::MemoryReembedQueued(_)
            | RoderEvent::MemoryProviderChanged(_)
            | RoderEvent::KnowledgeSaved(_)
            | RoderEvent::KnowledgeUpdated(_)
            | RoderEvent::KnowledgeArchived(_)
            | RoderEvent::KnowledgeLinked(_)
            | RoderEvent::RemoteServerStarted(_)
            | RoderEvent::RemoteServerStopped(_)
            | RoderEvent::RemoteAuthFailed(_)
            | RoderEvent::RemoteClientConnected(_)
            | RoderEvent::RemoteClientDisconnected(_)
            | RoderEvent::ThreadGoalUpdated(_)
            | RoderEvent::ThreadGoalCleared(_)
            | RoderEvent::RoadmapChanged(_)
            | RoderEvent::AutomationCreated(_)
            | RoderEvent::AutomationUpdated(_)
            | RoderEvent::AutomationDeleted(_)
            | RoderEvent::AutomationDue(_)
            | RoderEvent::AutomationLeased(_)
            | RoderEvent::AutomationQueued(_)
            | RoderEvent::AutomationSkipped(_)
            | RoderEvent::AutomationLeaseExpired(_)
            | RoderEvent::SkillsCatalogLoaded(_)
            | RoderEvent::SkillConfigApplied(_)
            | RoderEvent::RunnerLifecycle(_)
            | RoderEvent::TeamStarted(_)
            | RoderEvent::TeamMemberStarted(_)
            | RoderEvent::TeamMemberStatusChanged(_)
            | RoderEvent::TeamDisplayModeChanged(_)
            | RoderEvent::TeamTaskChanged(_)
            | RoderEvent::TeamCleanupCompleted(_) => None,
            RoderEvent::ProcessStarted(e) => e.process.turn_id.as_ref(),
            RoderEvent::ProcessOutput(e) => e.turn_id.as_ref(),
            RoderEvent::ProcessExited(e) => e.process.turn_id.as_ref(),
            RoderEvent::ProcessStopping(_) => None,
            RoderEvent::ProcessStopped(e) => e.process.turn_id.as_ref(),
            RoderEvent::ProcessFailed(e) => e.process.turn_id.as_ref(),
            RoderEvent::AutomationStarted(e) => e.run.turn_id.as_ref(),
            RoderEvent::AutomationCompleted(e) => e.run.turn_id.as_ref(),
            RoderEvent::AutomationFailed(e) => e.run.turn_id.as_ref(),
            RoderEvent::WorkflowRunDrafted(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowApprovalRequested(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowRunApproved(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowRunDenied(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowRunQueued(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowRunStarted(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowPhaseStarted(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowPhaseCompleted(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowAgentQueued(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowAgentStarted(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowAgentCompleted(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowAgentFailed(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowOutputRecorded(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowCheckpointRecorded(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowRunPaused(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowRunResumed(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowRunStopped(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowRunCompleted(e) => e.turn_id.as_ref(),
            RoderEvent::WorkflowRunFailed(e) => e.turn_id.as_ref(),
            RoderEvent::ReviewStarted(e) => Some(&e.turn_id),
            RoderEvent::ReviewCompleted(e) => Some(&e.turn_id),
            RoderEvent::ReviewFailed(e) => e.turn_id.as_ref(),
            RoderEvent::ReviewPublished(_) => None,
        }
    }
}
