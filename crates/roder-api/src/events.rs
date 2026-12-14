use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::automations::{
    AutomationCompleted, AutomationCreated, AutomationDeleted, AutomationDue, AutomationFailed,
    AutomationLeaseExpired, AutomationLeased, AutomationQueued, AutomationSkipped,
    AutomationStarted, AutomationUpdated,
};
use crate::code_index::{
    CodeIndexChunked, CodeIndexEmbedded, CodeIndexFailed, CodeIndexProofFilteredResultDropped,
    CodeIndexReady, CodeIndexStale, CodeIndexingStarted,
};
use crate::discovery::{
    DiscoveryAuthRequired, DiscoveryCatalogBuilt, DiscoveryItemPromoted, DiscoveryItemRead,
    DiscoveryItemUpdated, DiscoveryPromotionExpired, DiscoveryPromotionReused,
    DiscoveryWarmCacheHit,
};
use crate::dynamic_workflows::{
    WorkflowAgentCompleted, WorkflowAgentFailed, WorkflowAgentQueued, WorkflowAgentStarted,
    WorkflowApprovalRequested, WorkflowCheckpointRecorded, WorkflowOutputRecorded,
    WorkflowPhaseCompleted, WorkflowPhaseStarted, WorkflowRunApproved, WorkflowRunCompleted,
    WorkflowRunDenied, WorkflowRunDrafted, WorkflowRunFailed, WorkflowRunPaused, WorkflowRunQueued,
    WorkflowRunResumed, WorkflowRunStarted, WorkflowRunStopped,
};
use crate::goals::{ThreadGoalCleared, ThreadGoalUpdated};
use crate::lifecycle::TurnLifecycleRecord;
use crate::processes::{
    ProcessExited, ProcessFailed, ProcessOutput, ProcessStarted, ProcessStopped, ProcessStopping,
};
use crate::reliability::{
    ReliabilityFailureRecorded, ReliabilityLimitRecorded, ReliabilityMetricRecorded,
    ReliabilityRetryRecorded,
};
use crate::retrieval::{
    RetrievalDiscoveryItemPromoted, RetrievalPromotionSkipped, RetrievalResultUsed,
    RetrievalRouteAccepted, RetrievalRouteFailed, RetrievalRouteIgnored, RetrievalRoutePlanned,
};
use crate::skills::{
    SkillActivationResolved, SkillAutoActivated, SkillConfigApplied, SkillIndexRendered,
    SkillInvoked, SkillSkipped, SkillsCatalogLoaded,
};
use crate::subagents::{
    AgentSwarmCompleted, AgentSwarmModeChanged, AgentSwarmProgress, AgentSwarmStarted,
    UltraModeChanged,
};

pub use crate::policy_mode::{
    PolicyBypassActive, PolicyDecisionRecorded, PolicyExitPlanRequested, PolicyExitPlanResolved,
    PolicyModeChanged,
};
pub use crate::tasks::{TaskCancelled, TaskCompleted, TaskFailed, TaskOutput, TaskStarted};

mod core_events;
mod domain_events;
mod kind_source;
mod receiver;
mod scope;
#[cfg(test)]
mod tests;
mod workspace_events;

pub use core_events::*;
pub use domain_events::*;
pub use receiver::EventReceiver;
pub use workspace_events::*;

pub type ThreadId = String;
pub type TurnId = String;
pub type EventId = String;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum EventSource {
    Runtime,
    Core,
    Provider,
    Tool,
    AppServer,
    Tui,
    Extension,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RoderEvent {
    RuntimeStarted(RuntimeStarted),
    ExtensionRegistered(ExtensionRegistered),
    ExtensionEventEmitted(ExtensionEventEmitted),
    EventSinkFailed(EventSinkFailed),
    ThreadCreated(ThreadCreated),
    ThreadLoaded(ThreadLoaded),
    ThreadForkRequested(ThreadForkRequested),
    ThreadForked(ThreadForked),
    ThreadForkFailed(ThreadForkFailed),
    ThreadForkRemoved(ThreadForkRemoved),
    TurnStarted(TurnStarted),
    ContextAssemblyStarted(ContextAssemblyStarted),
    ContextBlockAdded(ContextBlockAdded),
    ContextAssemblyCompleted(ContextAssemblyCompleted),
    ContextEntrypointCandidatesInjected(ContextEntrypointCandidatesInjected),
    ContextCompactionStarted(ContextCompactionStarted),
    ContextCompactionRecorded(ContextCompactionRecorded),
    ContextCompactionSkipped(ContextCompactionSkipped),
    InferenceRoutingDecision(InferenceRoutingDecisionEvent),
    InferenceStarted(InferenceStarted),
    InferenceEventReceived(InferenceEventReceived),
    ToolCallRequested(ToolCallRequested),
    HookRunRecorded(HookRunRecorded),
    ToolCallValidationRecorded(ToolCallValidationRecorded),
    ReliabilityFailureRecorded(ReliabilityFailureRecorded),
    ReliabilityRetryRecorded(ReliabilityRetryRecorded),
    ReliabilityLimitRecorded(ReliabilityLimitRecorded),
    ReliabilityMetricRecorded(ReliabilityMetricRecorded),
    CodeIndexingStarted(CodeIndexingStarted),
    CodeIndexChunked(CodeIndexChunked),
    CodeIndexEmbedded(CodeIndexEmbedded),
    CodeIndexReady(CodeIndexReady),
    CodeIndexStale(CodeIndexStale),
    CodeIndexFailed(CodeIndexFailed),
    CodeIndexProofFilteredResultDropped(CodeIndexProofFilteredResultDropped),
    ApprovalRequested(ApprovalRequested),
    ApprovalResolved(ApprovalResolved),
    ExternalToolCallRequested(ExternalToolCallRequested),
    ExternalToolCallResolved(ExternalToolCallResolved),
    UserInputRequested(UserInputRequested),
    UserInputResolved(UserInputResolved),
    BackendUiUpdated(crate::backend::BackendUiUpdate),
    BackendQueueUpdated(crate::backend::BackendQueueUpdate),
    BackendModelUpdated(BackendModelUpdated),
    TaskLedgerUpdated(TaskLedgerUpdated),
    VerificationRequired(VerificationRequired),
    VerificationCompleted(VerificationCompleted),
    VerificationSkipped(VerificationSkipped),
    PolicyDecisionRecorded(PolicyDecisionRecorded),
    PolicyBypassActive(PolicyBypassActive),
    PolicyModeChanged(PolicyModeChanged),
    AgentSwarmModeChanged(AgentSwarmModeChanged),
    AgentSwarmStarted(AgentSwarmStarted),
    AgentSwarmProgress(AgentSwarmProgress),
    AgentSwarmCompleted(AgentSwarmCompleted),
    UltraModeChanged(UltraModeChanged),
    PolicyExitPlanRequested(PolicyExitPlanRequested),
    PolicyExitPlanResolved(PolicyExitPlanResolved),
    ToolCallStarted(ToolCallStarted),
    ToolCallCompleted(ToolCallCompleted),
    ToolOutputDelta(ToolOutputDelta),
    ToolOutputTruncated(ToolOutputTruncated),
    SubagentStarted(SubagentStarted),
    SubagentMessage(SubagentMessage),
    SubagentToolCall(SubagentToolCall),
    SubagentCompleted(SubagentCompleted),
    SubagentFailed(SubagentFailed),
    SubagentTraceCreated(SubagentTraceCreated),
    SubagentTraceDelta(SubagentTraceDeltaEvent),
    SubagentTraceStatusChanged(SubagentTraceStatusChanged),
    SubagentTraceCompleted(SubagentTraceCompleted),
    SubagentTraceFailed(SubagentTraceFailed),
    PlanReviewCreated(PlanReviewCreated),
    PlanReviewStatusChanged(PlanReviewStatusChanged),
    PlanReviewCommentAdded(PlanReviewCommentAdded),
    PlanReviewRewritten(PlanReviewRewritten),
    PlanReviewApproved(PlanReviewApproved),
    PlanReviewRejected(PlanReviewRejected),
    HunkRecorded(HunkRecorded),
    WorkspaceChangeObserved(WorkspaceChangeObserved),
    HunkRollbackRequested(HunkRollbackRequested),
    HunkRollbackCompleted(HunkRollbackCompleted),
    WorkflowImportsDetected(WorkflowImportsDetected),
    WorkflowImportPreviewed(WorkflowImportPreviewed),
    WorkflowImportEnabled(WorkflowImportEnabled),
    WorkflowImportDisabled(WorkflowImportDisabled),
    WorkflowImportStale(WorkflowImportStale),
    WorkflowImportFailed(WorkflowImportFailed),
    WorkflowRunDrafted(WorkflowRunDrafted),
    WorkflowApprovalRequested(WorkflowApprovalRequested),
    WorkflowRunApproved(WorkflowRunApproved),
    WorkflowRunDenied(WorkflowRunDenied),
    WorkflowRunQueued(WorkflowRunQueued),
    WorkflowRunStarted(WorkflowRunStarted),
    WorkflowPhaseStarted(WorkflowPhaseStarted),
    WorkflowPhaseCompleted(WorkflowPhaseCompleted),
    WorkflowAgentQueued(WorkflowAgentQueued),
    WorkflowAgentStarted(WorkflowAgentStarted),
    WorkflowAgentCompleted(WorkflowAgentCompleted),
    WorkflowAgentFailed(WorkflowAgentFailed),
    WorkflowOutputRecorded(WorkflowOutputRecorded),
    WorkflowCheckpointRecorded(WorkflowCheckpointRecorded),
    WorkflowRunPaused(WorkflowRunPaused),
    WorkflowRunResumed(WorkflowRunResumed),
    WorkflowRunStopped(WorkflowRunStopped),
    WorkflowRunCompleted(WorkflowRunCompleted),
    WorkflowRunFailed(WorkflowRunFailed),
    MediaArtifactCreated(MediaArtifactCreated),
    MediaArtifactUpdated(MediaArtifactUpdated),
    MediaArtifactDeleted(MediaArtifactDeleted),
    MediaPreviewReady(MediaPreviewReady),
    ContextArtifactCreated(ContextArtifactCreated),
    ContextArtifactAppended(ContextArtifactAppended),
    ContextArtifactCapped(ContextArtifactCapped),
    ContextArtifactDeleted(ContextArtifactDeleted),
    ContextArtifactRetentionExpired(ContextArtifactRetentionExpired),
    DiscoveryCatalogBuilt(DiscoveryCatalogBuilt),
    DiscoveryItemUpdated(DiscoveryItemUpdated),
    DiscoveryAuthRequired(DiscoveryAuthRequired),
    DiscoveryItemRead(DiscoveryItemRead),
    DiscoveryItemPromoted(DiscoveryItemPromoted),
    DiscoveryPromotionReused(DiscoveryPromotionReused),
    DiscoveryWarmCacheHit(DiscoveryWarmCacheHit),
    DiscoveryPromotionExpired(DiscoveryPromotionExpired),
    RetrievalRoutePlanned(RetrievalRoutePlanned),
    RetrievalRouteAccepted(RetrievalRouteAccepted),
    RetrievalRouteIgnored(RetrievalRouteIgnored),
    RetrievalRouteFailed(RetrievalRouteFailed),
    RetrievalResultUsed(RetrievalResultUsed),
    RetrievalDiscoveryItemPromoted(RetrievalDiscoveryItemPromoted),
    RetrievalPromotionSkipped(RetrievalPromotionSkipped),
    MemorySaved(MemorySaved),
    MemoryUpdated(MemoryUpdated),
    MemoryDeleted(MemoryDeleted),
    MemoryQueried(MemoryQueried),
    MemoryRecallReady(MemoryRecallReady),
    MemoryReembedQueued(MemoryReembedQueued),
    MemoryProviderChanged(MemoryProviderChanged),
    MemoryObservationRecorded(MemoryObservationRecorded),
    KnowledgeSaved(KnowledgeSaved),
    KnowledgeUpdated(KnowledgeUpdated),
    KnowledgeArchived(KnowledgeArchived),
    KnowledgeLinked(KnowledgeLinked),
    RemoteServerStarted(RemoteServerStarted),
    RemoteServerStopped(RemoteServerStopped),
    RemoteAuthFailed(RemoteAuthFailed),
    RemoteClientConnected(RemoteClientConnected),
    RemoteClientDisconnected(RemoteClientDisconnected),
    ThreadGoalUpdated(ThreadGoalUpdated),
    ThreadGoalCleared(ThreadGoalCleared),
    RoadmapChanged(RoadmapChanged),
    AutomationCreated(AutomationCreated),
    AutomationUpdated(AutomationUpdated),
    AutomationDeleted(AutomationDeleted),
    AutomationDue(AutomationDue),
    AutomationLeased(AutomationLeased),
    AutomationQueued(AutomationQueued),
    AutomationStarted(AutomationStarted),
    AutomationCompleted(AutomationCompleted),
    AutomationFailed(AutomationFailed),
    AutomationSkipped(AutomationSkipped),
    AutomationLeaseExpired(AutomationLeaseExpired),
    SkillsCatalogLoaded(SkillsCatalogLoaded),
    SkillConfigApplied(SkillConfigApplied),
    SkillActivationResolved(SkillActivationResolved),
    SkillIndexRendered(SkillIndexRendered),
    SkillInvoked(SkillInvoked),
    SkillAutoActivated(SkillAutoActivated),
    SkillSkipped(SkillSkipped),
    TaskStarted(TaskStarted),
    TaskOutput(TaskOutput),
    TaskCompleted(TaskCompleted),
    TaskFailed(TaskFailed),
    TaskCancelled(TaskCancelled),
    ProcessStarted(ProcessStarted),
    ProcessOutput(ProcessOutput),
    ProcessExited(ProcessExited),
    ProcessStopping(ProcessStopping),
    ProcessStopped(ProcessStopped),
    ProcessFailed(ProcessFailed),
    FileChangePreviewReady(FileChangePreviewReady),
    PatchProgress(crate::patch_progress::PatchProgress),
    FileChanged(FileChanged),
    TranscriptItemAppended(TranscriptItemAppended),
    TurnCompleted(TurnCompleted),
    TurnFailed(TurnFailed),
    TurnPartialResult(TurnPartialResult),
    TurnDeadlineExceeded(TurnDeadlineExceeded),
    TurnLifecycleUpdated(TurnLifecycleRecord),
    TurnInterrupted(TurnInterrupted),
    TurnSteered(TurnSteered),
    RunnerLifecycle(RunnerLifecycle),
    TeamStarted(TeamStarted),
    TeamMemberStarted(TeamMemberStarted),
    TeamMemberStatusChanged(TeamMemberStatusChanged),
    TeamMemberMessageDelta(TeamMemberMessageDelta),
    TeamMemberCompleted(TeamMemberCompleted),
    TeamDisplayModeChanged(TeamDisplayModeChanged),
    TeamTaskChanged(TeamTaskChanged),
    TeamCleanupCompleted(TeamCleanupCompleted),
    ReviewStarted(ReviewStarted),
    ReviewCompleted(ReviewCompleted),
    ReviewFailed(ReviewFailed),
    ReviewPublished(ReviewPublished),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventEnvelope {
    pub event_id: EventId,
    pub seq: u64,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
    pub source: EventSource,
    pub kind: String,
    pub thread_id: Option<ThreadId>,
    pub turn_id: Option<TurnId>,
    pub event: RoderEvent,
}

impl EventEnvelope {
    pub fn matches_filter(&self, filter: &EventFilter) -> bool {
        filter.matches(self)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EventFilter {
    pub thread_id: Option<ThreadId>,
    pub turn_id: Option<TurnId>,
    pub source: Option<EventSource>,
    pub kinds: Vec<String>,
}

impl EventFilter {
    pub fn for_thread(thread_id: impl Into<ThreadId>) -> Self {
        Self {
            thread_id: Some(thread_id.into()),
            ..Self::default()
        }
    }

    pub fn for_turn(thread_id: impl Into<ThreadId>, turn_id: impl Into<TurnId>) -> Self {
        Self {
            thread_id: Some(thread_id.into()),
            turn_id: Some(turn_id.into()),
            ..Self::default()
        }
    }

    pub fn with_source(mut self, source: EventSource) -> Self {
        self.source = Some(source);
        self
    }

    pub fn with_kind(mut self, kind: impl Into<String>) -> Self {
        self.kinds.push(kind.into());
        self
    }

    pub fn matches(&self, envelope: &EventEnvelope) -> bool {
        if self
            .thread_id
            .as_ref()
            .is_some_and(|thread_id| envelope.thread_id.as_ref() != Some(thread_id))
        {
            return false;
        }
        if self
            .turn_id
            .as_ref()
            .is_some_and(|turn_id| envelope.turn_id.as_ref() != Some(turn_id))
        {
            return false;
        }
        if self
            .source
            .as_ref()
            .is_some_and(|source| &envelope.source != source)
        {
            return false;
        }
        if !self.kinds.is_empty() && !self.kinds.iter().any(|kind| kind == &envelope.kind) {
            return false;
        }
        true
    }
}
