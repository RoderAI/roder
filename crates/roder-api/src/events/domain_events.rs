use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::{ThreadId, TurnId};
use crate::knowledge::{KnowledgeDocId, KnowledgeDocSummary, KnowledgeLinkType};
use crate::memory::{MemoryCitation, MemoryId, MemoryProviderSelection, MemoryRecord, MemoryScope};
use crate::review::{ReviewId, ReviewOutput, ReviewPublishSkip, ReviewPublisherId, ReviewTarget};
use crate::teams::{
    AgentTeamDisplayMode, TeamId, TeamMemberDescriptor, TeamMemberId, TeamMemberStatus,
    TeamTaskDescriptor,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerLifecycle {
    pub destination_id: String,
    pub provider_id: String,
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamStarted {
    pub team_id: TeamId,
    pub lead_thread_id: ThreadId,
    pub display_mode: AgentTeamDisplayMode,
    pub members: Vec<TeamMemberDescriptor>,
    pub tasks: Vec<TeamTaskDescriptor>,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMemberStarted {
    pub team_id: TeamId,
    pub member: TeamMemberDescriptor,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMemberStatusChanged {
    pub team_id: TeamId,
    pub member_id: TeamMemberId,
    pub member_thread_id: ThreadId,
    pub status: TeamMemberStatus,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMemberMessageDelta {
    pub team_id: TeamId,
    pub member_id: TeamMemberId,
    pub member_thread_id: ThreadId,
    pub turn_id: TurnId,
    pub delta: String,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMemberCompleted {
    pub team_id: TeamId,
    pub member_id: TeamMemberId,
    pub member_thread_id: ThreadId,
    pub turn_id: Option<TurnId>,
    pub status: TeamMemberStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamDisplayModeChanged {
    pub team_id: TeamId,
    pub display_mode: AgentTeamDisplayMode,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamTaskChanged {
    pub team_id: TeamId,
    pub task: TeamTaskDescriptor,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamCleanupCompleted {
    pub team_id: TeamId,
    pub forced: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemorySaved {
    pub memory: MemoryRecord,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryUpdated {
    pub memory: MemoryRecord,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryDeleted {
    pub memory_id: MemoryId,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryQueried {
    pub scope: Option<MemoryScope>,
    pub query: String,
    pub result_count: usize,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryRecallReady {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub citations: Vec<MemoryCitation>,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryReembedQueued {
    pub scope: Option<MemoryScope>,
    pub provider: MemoryProviderSelection,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryProviderChanged {
    pub provider: MemoryProviderSelection,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryObservationRecorded {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub memory_id: MemoryId,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeSaved {
    pub document: KnowledgeDocSummary,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeUpdated {
    pub document: KnowledgeDocSummary,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeArchived {
    pub doc_id: KnowledgeDocId,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeLinked {
    pub from: KnowledgeDocId,
    pub to: KnowledgeDocId,
    pub link_type: KnowledgeLinkType,
    pub removed: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteServerStarted {
    pub listen_addr: String,
    pub connect_urls: Vec<String>,
    pub token_preview: String,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteServerStopped {
    pub listen_addr: String,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteAuthFailed {
    pub remote_addr: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteClientConnected {
    pub remote_addr: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteClientDisconnected {
    pub remote_addr: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoadmapChanged {
    pub event_kind: String,
    pub path: String,
    pub task_id: Option<String>,
    pub thread_id: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

/// A review runs in its own detached thread, so `thread_id` is the thread the
/// review was requested from, `review_thread_id` is the detached thread, and
/// `turn_id` is the review turn inside it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewStarted {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub review_id: ReviewId,
    pub review_thread_id: ThreadId,
    pub target: ReviewTarget,
    pub label: String,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewCompleted {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub review_id: ReviewId,
    pub review_thread_id: ThreadId,
    pub output: ReviewOutput,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewFailed {
    pub thread_id: ThreadId,
    /// Absent when the review failed before its turn was admitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    pub review_id: ReviewId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_thread_id: Option<ThreadId>,
    pub error: String,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewPublished {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<ThreadId>,
    pub review_id: ReviewId,
    pub publisher_id: ReviewPublisherId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub published_findings: usize,
    #[serde(default)]
    pub skipped: Vec<ReviewPublishSkip>,
    pub dry_run: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolOutputDelta {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub tool_id: String,
    pub delta: String,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolOutputTruncated {
    pub thread_id: ThreadId,
    pub turn_id: TurnId,
    pub tool_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    pub original_line_count: u64,
    pub original_char_count: u64,
    pub inline_char_count: u64,
    pub artifact_backed: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub timestamp: OffsetDateTime,
}
