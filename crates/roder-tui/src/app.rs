#![allow(dead_code, clippy::collapsible_if, clippy::too_many_arguments)]
mod agent_activity;
mod agent_backend;
mod approvals;
mod automations;
mod backend_ui;
mod bottom_bar;
mod chrome;
mod claude_menu;
mod clipboard;
mod commands;
mod compact;
mod composer;
mod composer_render;
mod context_settings;
mod context_window;
mod desktop_queue;
mod dialog;
mod event_loop;
mod native_panel;
mod native_roadmap;
mod surface;
pub use goals::NativeGoalAction;
pub use native_panel::{NativeOption, NativePanel};
pub use plan_panel::{PlanItem, PlanStatus};
pub use roder_api::goals::MAX_THREAD_GOAL_OBJECTIVE_CHARS;
pub use roder_protocol::{ThreadGoal as NativeGoal, ThreadGoalStatus as NativeGoalStatus};
pub use surface::{
    NativeAttention, NativeAutomation, NativeAutomationChange, NativeCompletedReply,
    NativeDictation, NativeInput, NativeLivePatch, NativeMessage, NativePalette, NativePrompt,
    NativeQueueAction, NativeSurface, NativeTabLocation, NativeThread, NativeThreadAction,
    NativeThreadHistory, NativeThreadOutcome, NativeThreadRefresh, NativeToolCall, NativeViewState,
    NativeWindowPort,
};
pub use tool_timeline::ToolTimelineStatus;
mod drafts;
mod file_context;
mod forks;
mod goals;
mod header;
mod init;
mod inline_completions;
mod input_queue;
mod key_dispatch;
mod knowledge;
mod media;
#[allow(dead_code)]
mod memories;
mod mention;
mod modes;
mod mouse_actions;
mod mouse_interaction;
mod mouse_layer;
mod palette_ui;
mod pickers;
#[cfg(test)]
mod plan_hunk_tests;
mod plan_panel;
mod plan_review;
mod plugin_browser;
mod preview_layout;
mod processes;
mod progress;
mod prompt_admission;
mod prompt_queue;
mod prompt_recovery;
pub mod provider_setup;
mod queue_reorder;
#[allow(dead_code)]
mod remote;
mod remote_node;
mod render_root;
mod render_widgets;
mod review;
mod review_panel;
mod rex_status;
mod roadmap_mode;
mod roadmap_workspace;
mod rpc;
mod runner;
mod scroll_accel;
mod shortcuts;
mod side_chat;
#[allow(dead_code)]
mod skills;
mod slash_commands;
mod smooth_scroll;
mod source_copy;
mod state;
mod stream_animation;
mod subagent_trace;
#[cfg(test)]
mod subagent_trace_tests;
#[allow(dead_code)]
mod team_panes;
mod team_ui;
mod terminal_theme;
#[cfg(test)]
mod tests;
mod theme;
mod thread_automation;
mod thread_export;
mod thread_queue;
mod thread_rename;
mod thread_resume;
mod thread_stats;
mod tool_detail;
mod tool_timeline;
mod transcript_hyperlinks;
mod turn_recording;
mod turn_stream;
mod turn_timer;
mod types;
mod user_config;
mod voice;
mod webwright;
mod welcome;
mod workflow_import;
mod workflows;

use approvals::*;
use context_window::*;
use event_loop::*;
use inline_completions::*;
use modes::*;
use mouse_interaction::*;
use pickers::*;
use prompt_queue::*;
use render_root::*;
use render_widgets::*;
use rpc::*;
use slash_commands::*;
use state::{ResumeHistoryState, RoadmapThreadResponse, ThreadParts};
pub use state::{TuiApp, TuiExitSummary, TuiStartup};
use stream_animation::StreamAnimation;
use theme::*;
use turn_recording::*;
pub use types::TuiRunOptions;
use types::*;
use user_config::*;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
#[cfg(test)]
use crossterm::event::KeyboardEnhancementFlags;
use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{
        Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Widget, Wrap,
    },
};
use roder_api::ModelRef;
use roder_api::catalog::{lookup_provider_model, normalize_provider_id};
use roder_api::events::RoderEvent;
use roder_api::inference::{
    HostedWebSearchMode, ProviderAuthType, ReasoningEffortDescriptor, TokenUsage,
};
use roder_api::inference_routing::ModelSelectionMode;
use roder_api::policy_mode::{PolicyDecision, PolicyMode};
use roder_api::skills::{SkillActivationState, SkillDescriptor};
use roder_api::transcript::InputImage;
use roder_api_transcript::ApiTranscriptRecord;
use roder_app_client::{
    AppClient, AppEventReceiver, LocalClient, remote::RemoteHost, transcript::TranscriptRecorder,
};
#[cfg(test)]
use roder_app_server::{AppServer, LocalAppClient};
use roder_protocol::{
    AgentsListResult, CommandDescriptor, CommandsExpandParams, CommandsExpandResult,
    CommandsListResult, Item, JsonRpcRequest, JsonRpcResponse, ModelSelectChoice,
    ModelSelectParams, ModelSelectResult, ProviderAuthResult, ProviderClearParams,
    ProviderClearResult, ProviderConfigureParams, ProviderConfigureResult, ProviderDescriptor,
    ProviderSelectParams, ProvidersListResult, RunnersListResult, RunnersSelectParams,
    RunnersSelectResult, SettingsGetResult, SettingsSetDefaultModeParams,
    SettingsSetDefaultModeResult, SettingsSetFileBackedDynamicContextParams,
    SettingsSetFileBackedDynamicContextResult, SettingsSetSearchIndexParams,
    SettingsSetSearchIndexResult, SettingsSetShellParams, SettingsSetShellResult,
    SettingsSetWebSearchParams, SettingsSetWebSearchResult, ShellSettings,
    SpeechProvidersListResult, TasksGetParams, TasksGetResult, TasksListResult, TeamReadParams,
    TeamReadResult, Thread, ThreadGoal, ThreadResolveApprovalParams, ThreadResolveApprovalResult,
    ThreadResolveUserInputParams, ThreadResolveUserInputResult, ThreadSetAgentSwarmModeResult,
    ThreadSetModeParams, ThreadSetModeResult, ThreadSetUltraModeResult, ThreadStartParams,
    ThreadStartResult, ThreadStateResult, Turn, TurnInputItem, TurnInterruptParams,
    TurnInterruptResult, TurnStartParams, TurnSteerParams, WebSearchProviderStatus,
    WebSearchSettings, WorkspaceCreateParams, WorkspaceCreateResult, WorkspaceRootInput,
};
use serde_json::Value;
use tokio::process::Command;
use tui_textarea::TextArea;

use self::commands::built_in_command_catalog;
use crate::browser;
use crate::frame_snapshot;
use crate::palette::sources::provider_is_configured_for_picker;
use crate::palette::{PaletteEntry, render::PaletteTheme};
use crate::roadmap::RoadmapModeState;
#[cfg(test)]
use crate::runtime_io::keyboard_enhancement_flags;
use crate::runtime_io::{
    CrosstermInputSource, SystemClock, TerminalSession, TuiClock, TuiInputRecorder, TuiInputSource,
};
pub use agent_backend::{AgentBackendChoice, RequestedBackendSwitch};
use composer::{
    ComposerKeyAction, composer_mode, composer_text, composer_textarea, handle_composer_key,
    shell_command_from_input,
};
use composer_render::{ComposerChrome, apply_composer_style, composer_height, render_composer};
use input_queue::{PendingPrompt, PromptQueue, queue_status};
use plan_panel::{
    PlanPanelState, plan_counter_area, plan_panel_height, render_plan_counter, render_plan_panel,
};
use plugin_browser::PluginBrowserState;
use progress::{ProgressReporter, TerminalProgress, WaitKind};
use prompt_admission::{PendingTurnRequest, PromptAdmission};
use remote::render_remote_panel_lines;
pub use remote::{RemotePanelController, RemotePanelSnapshot};
use review_panel::{ReviewPanelState, findings_transcript};
use roadmap_workspace::{RoadmapWorkspaceMeta, render_roadmap_workspace};
use roder_roadmap::ThreadAttachment;
use scroll_accel::ScrollSettings;
use team_ui::{TeamUiState, is_team_focus_next_key, is_team_focus_previous_key};
use tool_detail::{ToolDetailAction, ToolDetailModal, render_tool_detail_modal};
use tool_timeline::{
    TimelineFocus, TimelineSettings, TimelineState, ToolTimelineEntry, TurnCompletedSummary,
    fallback_entry,
};
use turn_timer::TurnTimer;
use voice::{VoiceConfig, VoiceMode, VoiceState};
