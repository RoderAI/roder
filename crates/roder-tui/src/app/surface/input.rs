//! Host commands routed to a single controller.
use crossterm::event::Event;

#[derive(Clone, Copy)]
pub enum NativeQueueAction {
    Edit,
    Remove,
    Steer,
    /// Anchor to another prompt's ID so dispatch cannot shift the drop target.
    Move {
        target_id: u64,
        after: bool,
    },
}

pub enum NativeInput {
    Goal {
        expected: Box<crate::app::NativeGoal>,
        action: crate::app::NativeGoalAction,
    },
    /// A successful server rename may arrive after this tab has switched threads.
    ThreadRenamed {
        backend: String,
        thread: String,
        title: String,
    },
    /// Refresh this tab after Flash has saved the shared theme preference.
    SetTheme(String),
    /// Follow the native window without persisting a terminal theme change.
    SystemAppearance {
        dark: bool,
    },
    /// Preview in this window only. None restores the exact pre-picker palette.
    PreviewTheme(Option<String>),
    ToggleDictation,
    CancelDictation,
    Event(Event),
    NavigateQuestion {
        request_id: String,
        skip_remaining: bool,
    },
    PanelAction {
        request_id: Option<String>,
        title: String,
        label: String,
        index: usize,
    },
    PositionComposer {
        thread: String,
        line: usize,
        column: usize,
        extend: bool,
    },
    TeamMember(String),
    MoreHistory {
        thread: String,
    },
    OpenTool(String),
    Mention(String),
    Queue(u64, NativeQueueAction),
    FinishQueueEdit {
        id: u64,
        save: bool,
    },
    Models,
    ClosePicker,
    Effort,
    Permissions,
    SteerComposer(String),
    QueueComposer,
    RestoreDraft {
        paths: Vec<std::path::PathBuf>,
        thread: String,
        text: String,
    },
    SelectComposer,
    AttachFiles(Vec<std::path::PathBuf>),
    PasteImage {
        extension: &'static str,
        bytes: Vec<u8>,
    },
    RemoveAttachment(usize, String),
    Suggestion(String),
    Threads,
    Accounts,
    Commands,
    SelectModelQuery(bool),
    Filter(Option<String>),
    Select {
        source: String,
        id: String,
    },
}
