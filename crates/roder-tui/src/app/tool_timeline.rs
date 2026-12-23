mod args;
mod history;
#[cfg(test)]
mod image_origin_tests;
mod interaction;
mod layout;
mod markdown;
mod messages;
mod native;
mod patch_preview;
mod preview;
mod render;
mod shell_summary;
pub(super) use shell_summary::command_display_lines;
mod source_copy;
mod stored_images;
pub(in crate::app) use stored_images::{
    StoredImages, cache_attachment, cache_clipboard_image, cache_inline,
};
#[cfg(test)]
mod tests;
mod tools;
mod virtualization;

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use super::transcript_hyperlinks::LinkTargets;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    buffer::Buffer,
    layout::{Rect, Size},
    text::{Line, Text},
};
use roder_api::events::{ThreadId, TurnId};
use roder_api::extension_state::ExtensionStateRecord;
use roder_api::interactive::{InteractiveRegion, RegionRect};
use roder_api::trace::{
    SubagentTraceDelta, SubagentTraceId, SubagentTraceStatus, SubagentTraceSummary,
};
use serde_json::Value;

use super::media::{ImageOrigin, ImagePreviews, is_media_output_tool, tool_image_paths};
use super::mouse_layer::MouseLayer;
use super::plan_review::PlanReviewRow;
use super::scroll_accel::{ScrollAccelState, ScrollDirection, ScrollSettings};
use super::stream_animation::{MessageRows, StreamAnimation, StreamAnimator, StreamEffects};
use super::subagent_trace::SubagentTraceRow;
use super::{NativeCompletedReply, NativePrompt, Theme, short_id};
use crate::transcript::context_menu::TranscriptContextMenu;
use crate::transcript::fold::{TranscriptFoldState, TranscriptFoldStateCodec};
use preview::tool_label;
use render::{max_scroll, visible_hit_rows};

pub(super) use messages::reasoning_visible_body;
use messages::*;
pub(super) use tools::is_shell_like_tool;

const BOTTOM_PADDING_ROWS: usize = 3;

const MESSAGE_FOLD_LINE_LIMIT: usize = 8;

const TOOL_COLLAPSE_LIMIT: usize = 6;

const TOOL_OVERFLOW_INDEX: usize = usize::MAX;

// Virtual rows count down below the overflow sentinel. Their anchor is the
// first successful tool, so expanding never changes real item or tool IDs.
fn work_row(anchor: usize) -> usize {
    TOOL_OVERFLOW_INDEX - 1 - anchor
}

fn work_anchor(index: usize) -> Option<usize> {
    (index > usize::MAX / 2 && index != TOOL_OVERFLOW_INDEX).then(|| work_row(index))
}

fn shifted_item_index(index: usize, count: usize) -> usize {
    match index {
        TOOL_OVERFLOW_INDEX => index,
        _ if work_anchor(index).is_some() => index - count,
        _ => index + count,
    }
}

const MIN_PAGE_SCROLL_ROWS: isize = 12;

const TIMELINE_OVERSCAN_ROWS: usize = 4;

const RUNNING_SHELL_TAIL_ROWS: usize = 12;

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub(super) struct TimelineSettings {
    pub message_folding: bool,
    pub stream_animation: StreamAnimation,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(super) struct ToolTimelineEntry {
    pub name: String,
    pub arguments: String,
}

impl ToolTimelineEntry {
    pub fn new(name: impl Into<String>, arguments: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            arguments: arguments.into(),
        }
    }

    pub fn label(&self) -> String {
        tool_label(&self.name, &self.arguments)
    }
}

pub(super) fn fallback_entry(name: impl Into<String>) -> ToolTimelineEntry {
    ToolTimelineEntry::new(name, "")
}

#[derive(Debug, Clone, Eq, PartialEq)]
enum TimelineItemKind {
    User(String, Vec<std::path::PathBuf>, NativePrompt),
    Assistant(AssistantMessage),
    Reasoning(AnimatedMessage),
    System(String),
    Compaction { text: String, running: bool },
    TerminalNotice(String),
    TurnCompleted(TurnCompletedSummary),
    Error(String),
    Shell(String),
    ShellOutput(String),
    Tool(ToolTimelineTool),
    SubagentTrace(Box<SubagentTraceRow>),
    PlanReview(Box<PlanReviewRow>),
}

#[derive(Clone)]
struct AnimatedMessage {
    text: String,
    animator: StreamAnimator,
}

impl AnimatedMessage {
    fn streaming(text: &str, now: Instant) -> Self {
        let mut animator = StreamAnimator::default();
        animator.push_delta(text, now);
        Self {
            text: text.to_string(),
            animator,
        }
    }

    fn complete(text: impl Into<String>) -> Self {
        let text = text.into();
        let mut animator = StreamAnimator::default();
        animator.set_full_text(text.clone());
        Self { text, animator }
    }

    fn push_delta(&mut self, text: &str, now: Instant) {
        self.text.push_str(text);
        self.animator.push_delta(text, now);
    }

    fn sync_animation(&mut self) {
        self.animator.sync_to_text(&self.text);
    }
}

impl PartialEq for AnimatedMessage {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for AnimatedMessage {}

impl std::fmt::Debug for AnimatedMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnimatedMessage")
            .field("text", &self.text)
            .finish_non_exhaustive()
    }
}

#[derive(Clone)]
struct AssistantMessage {
    source_id: crate::transcript::source_copy::SourceMessageId,
    text: String,
    phase: Option<String>,
    completed_reply: Option<NativeCompletedReply>,
    /// The provider finished this message, so later text starts a new row.
    ended: bool,
    animator: StreamAnimator,
}

impl AssistantMessage {
    fn accepts_delta(&self, phase: Option<&str>) -> bool {
        !self.ended && self.completed_reply.is_none() && self.phase.as_deref() == phase
    }

    fn mark_completed(&mut self, reply: NativeCompletedReply) {
        // Some providers do not label phases. Never treat commentary as a final answer.
        if matches!(self.phase.as_deref(), None | Some("" | "final_answer"))
            && !self.text.trim().is_empty()
        {
            self.completed_reply = Some(reply);
        }
    }

    fn streaming(text: &str, phase: Option<String>, now: Instant) -> Self {
        let mut animator = StreamAnimator::default();
        animator.push_delta(text, now);
        Self {
            source_id: crate::transcript::source_copy::SourceMessageId::fresh(),
            text: text.to_string(),
            phase,
            completed_reply: None,
            ended: false,
            animator,
        }
    }

    fn complete(text: impl Into<String>, phase: Option<String>) -> Self {
        let text = text.into();
        let mut animator = StreamAnimator::default();
        animator.set_full_text(text.clone());
        Self {
            source_id: crate::transcript::source_copy::SourceMessageId::fresh(),
            text,
            phase,
            completed_reply: None,
            ended: false,
            animator,
        }
    }

    fn push_delta(&mut self, text: &str, now: Instant) {
        self.text.push_str(text);
        self.animator.push_delta(text, now);
    }

    #[cfg(test)]
    fn sync_animation(&mut self) {
        self.animator.sync_to_text(&self.text);
    }
}

impl PartialEq for AssistantMessage {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
            && self.phase == other.phase
            && self.completed_reply == other.completed_reply
    }
}

impl Eq for AssistantMessage {}

impl std::fmt::Debug for AssistantMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssistantMessage")
            .field("text", &self.text)
            .field("phase", &self.phase)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(super) struct TurnCompletedSummary {
    pub wall_elapsed: Option<Duration>,
    pub elapsed: Duration,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub reasoning_tokens: Option<u32>,
    pub thread_tokens: u64,
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct TimelineItem {
    kind: TimelineItemKind,
}

#[derive(Debug, Clone, Eq, PartialEq)]
struct ToolTimelineTool {
    tool_id: String,
    entry: ToolTimelineEntry,
    status: ToolTimelineStatus,
    output: Option<String>,
    started_at: time::OffsetDateTime,
    /// Set when the tool completes or fails; the row shows `finished_at - started_at`.
    finished_at: Option<time::OffsetDateTime>,
    /// Live `agent_swarm` progress while the swarm is running, rendered as a
    /// "swarm: N/total done" tick until the final `<agent_swarm_result>` grid
    /// arrives.
    swarm_progress: Option<roder_api::subagents::AgentSwarmProgressSnapshot>,
}

impl ToolTimelineTool {
    fn mark_finished_if_terminal(&mut self) {
        match self.status {
            ToolTimelineStatus::Running => self.finished_at = None,
            ToolTimelineStatus::Completed | ToolTimelineStatus::Failed => {
                self.finished_at.get_or_insert_with(local_now);
            }
        }
    }

    /// How long the tool ran, or has been running so far.
    fn elapsed(&self, now: time::OffsetDateTime) -> time::Duration {
        self.finished_at.unwrap_or(now) - self.started_at
    }
}

fn local_now() -> time::OffsetDateTime {
    time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc())
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ToolTimelineStatus {
    Running,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum TimelineFocus {
    #[default]
    Composer,
    Timeline,
}

pub(super) struct TimelineRender {
    pub text: Text<'static>,
    #[allow(dead_code)]
    pub scroll: usize,
    pub text_scroll: u16,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
struct TimelineRenderCacheKey {
    width: u16,
    theme: Theme,
    selected: Option<usize>,
    show_all_tools: bool,
    message_folding: bool,
}

#[derive(Debug, Clone)]
struct TimelineRenderCache {
    key: TimelineRenderCacheKey,
    lines: Vec<Line<'static>>,
    line_ends: Vec<usize>,
    replaced: Option<layout::ReplacedLines>,
    row_items: Vec<(usize, usize)>,
    items: Vec<CachedTimelineItem>,
    visual_height: usize,
    tool_visibility: layout::ToolVisibility,
    latest_reasoning: Option<usize>,
    first_running_tool: Option<usize>,
    animation_frame: u64,
    link_targets: Arc<LinkTargets>,
    #[cfg(test)]
    rebuilt_from: usize,
}

#[derive(Debug, Clone, Copy)]
struct CachedTimelineItem {
    line_start: usize,
    link_start: usize,
    last_row: Option<usize>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(super) struct ToolDetail {
    pub tool_id: Option<String>,
    pub title: String,
    pub command: Option<String>,
    pub arguments: String,
    pub output: Option<String>,
    pub failed: bool,
    pub running: bool,
}

#[derive(Debug, Default)]
pub(super) struct TimelineState {
    items: Vec<TimelineItem>,
    stored_images: stored_images::StoredImages,
    patches: patch_preview::TurnPatches,
    image_previews: ImagePreviews,
    image_origin: ImageOrigin,
    tool_indices: HashMap<String, usize>,
    subagent_trace_indices: HashMap<SubagentTraceId, usize>,
    plan_review_indices: HashMap<String, usize>,
    render_cache: Option<TimelineRenderCache>,
    native_cache: std::sync::Mutex<Option<native::Snapshot>>,
    render_dirty_from: Option<usize>,
    streaming_item: Option<usize>,
    stream_effects: StreamEffects,
    selected: Option<usize>,
    fold_state: TranscriptFoldState,
    focus: TimelineFocus,
    auto_follow: bool,
    scroll_offset: usize,
    scroll_anchor: Option<layout::ScrollAnchor>,
    last_visual_height: usize,
    pending_scroll_from_end: Option<usize>,
    last_viewport_height: u16,
    hit_rows: Vec<(u16, usize)>,
    last_area: Option<Rect>,
    context_menu: Option<TranscriptContextMenu>,
    show_all_tools: bool,
    requested_detail: Option<ToolDetail>,
    scroll_accel: ScrollAccelState,
    settings: TimelineSettings,
}
