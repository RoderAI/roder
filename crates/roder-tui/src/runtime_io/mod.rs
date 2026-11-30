#[cfg(test)]
mod tests;
mod tmux;

use tmux::*;

use std::{
    io,
    time::{Duration, Instant},
};

#[cfg(any(not(windows), test))]
use crossterm::event::KeyboardEnhancementFlags;
#[cfg(not(windows))]
use crossterm::event::{PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags};
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
        EnableFocusChange, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyModifiers, MouseButton,
        MouseEvent, MouseEventKind,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};
use roder_api_transcript::{RecordedMouseButton, RecordedMouseEventKind, RecordedUiInput};

pub type LiveTerminal = Terminal<CrosstermBackend<io::Stdout>>;

pub trait TuiClock {
    fn now(&self) -> Instant;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl TuiClock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

pub trait TuiInputSource {
    fn poll(&self, timeout: Duration) -> io::Result<bool>;
    fn read(&mut self) -> io::Result<Event>;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CrosstermInputSource;

impl TuiInputSource for CrosstermInputSource {
    fn poll(&self, timeout: Duration) -> io::Result<bool> {
        event::poll(timeout)
    }

    fn read(&mut self) -> io::Result<Event> {
        event::read()
    }
}

pub trait TuiInputRecorder {
    fn record_input(&mut self, input: RecordedUiInput) -> anyhow::Result<()>;
}

impl<F> TuiInputRecorder for F
where
    F: FnMut(RecordedUiInput) -> anyhow::Result<()>,
{
    fn record_input(&mut self, input: RecordedUiInput) -> anyhow::Result<()> {
        self(input)
    }
}

pub struct RecordingInputSource<S, R> {
    inner: S,
    recorder: R,
}

impl<S, R> RecordingInputSource<S, R> {
    pub fn new(inner: S, recorder: R) -> Self {
        Self { inner, recorder }
    }

    pub fn into_inner(self) -> S {
        self.inner
    }
}

impl<S, R> TuiInputSource for RecordingInputSource<S, R>
where
    S: TuiInputSource,
    R: TuiInputRecorder,
{
    fn poll(&self, timeout: Duration) -> io::Result<bool> {
        self.inner.poll(timeout)
    }

    fn read(&mut self) -> io::Result<Event> {
        let event = self.inner.read()?;
        if let Some(input) = recorded_ui_input_from_event(&event) {
            self.recorder
                .record_input(input)
                .map_err(io::Error::other)?;
        }
        Ok(event)
    }
}

pub fn recorded_ui_input_from_event(event: &Event) -> Option<RecordedUiInput> {
    match event {
        Event::Key(key) => Some(recorded_key_input(*key)),
        Event::Paste(text) => Some(RecordedUiInput::Paste { text: text.clone() }),
        Event::Mouse(mouse) => recorded_mouse_input(*mouse),
        Event::Resize(cols, rows) => Some(RecordedUiInput::Resize {
            cols: *cols,
            rows: *rows,
        }),
        _ => None,
    }
}

fn recorded_key_input(key: KeyEvent) -> RecordedUiInput {
    let (code, char) = recorded_key_code(key.code);
    RecordedUiInput::Key {
        code,
        char,
        modifiers: recorded_modifiers(key.modifiers),
    }
}

fn recorded_key_code(code: KeyCode) -> (String, Option<char>) {
    match code {
        KeyCode::Backspace => ("backspace".to_string(), None),
        KeyCode::Enter => ("enter".to_string(), None),
        KeyCode::Left => ("left".to_string(), None),
        KeyCode::Right => ("right".to_string(), None),
        KeyCode::Up => ("up".to_string(), None),
        KeyCode::Down => ("down".to_string(), None),
        KeyCode::Home => ("home".to_string(), None),
        KeyCode::End => ("end".to_string(), None),
        KeyCode::PageUp => ("page-up".to_string(), None),
        KeyCode::PageDown => ("page-down".to_string(), None),
        KeyCode::Tab => ("tab".to_string(), None),
        KeyCode::BackTab => ("back-tab".to_string(), None),
        KeyCode::Delete => ("delete".to_string(), None),
        KeyCode::Insert => ("insert".to_string(), None),
        KeyCode::F(n) => (format!("f{n}"), None),
        KeyCode::Char(c) => ("char".to_string(), Some(c)),
        KeyCode::Null => ("null".to_string(), None),
        KeyCode::Esc => ("escape".to_string(), None),
        KeyCode::CapsLock => ("caps-lock".to_string(), None),
        KeyCode::ScrollLock => ("scroll-lock".to_string(), None),
        KeyCode::NumLock => ("num-lock".to_string(), None),
        KeyCode::PrintScreen => ("print-screen".to_string(), None),
        KeyCode::Pause => ("pause".to_string(), None),
        KeyCode::Menu => ("menu".to_string(), None),
        KeyCode::KeypadBegin => ("keypad-begin".to_string(), None),
        KeyCode::Media(media) => (format!("media:{media:?}"), None),
        KeyCode::Modifier(modifier) => (format!("modifier:{modifier:?}"), None),
    }
}

fn recorded_mouse_input(mouse: MouseEvent) -> Option<RecordedUiInput> {
    let kind = match mouse.kind {
        MouseEventKind::Down(button) => RecordedMouseEventKind::Down {
            button: recorded_mouse_button(button)?,
        },
        MouseEventKind::Up(button) => RecordedMouseEventKind::Up {
            button: recorded_mouse_button(button)?,
        },
        MouseEventKind::Drag(button) => RecordedMouseEventKind::Drag {
            button: recorded_mouse_button(button)?,
        },
        MouseEventKind::Moved => RecordedMouseEventKind::Moved,
        MouseEventKind::ScrollDown => RecordedMouseEventKind::ScrollDown,
        MouseEventKind::ScrollUp => RecordedMouseEventKind::ScrollUp,
        MouseEventKind::ScrollLeft => RecordedMouseEventKind::ScrollLeft,
        MouseEventKind::ScrollRight => RecordedMouseEventKind::ScrollRight,
    };

    Some(RecordedUiInput::Mouse {
        kind,
        column: mouse.column,
        row: mouse.row,
        modifiers: recorded_modifiers(mouse.modifiers),
    })
}

fn recorded_mouse_button(button: MouseButton) -> Option<RecordedMouseButton> {
    match button {
        MouseButton::Left => Some(RecordedMouseButton::Left),
        MouseButton::Right => Some(RecordedMouseButton::Right),
        MouseButton::Middle => Some(RecordedMouseButton::Middle),
    }
}

fn recorded_modifiers(modifiers: KeyModifiers) -> Vec<String> {
    let mut out = Vec::new();
    if modifiers.contains(KeyModifiers::CONTROL) {
        out.push("control".to_string());
    }
    if modifiers.contains(KeyModifiers::ALT) {
        out.push("alt".to_string());
    }
    if modifiers.contains(KeyModifiers::SHIFT) {
        out.push("shift".to_string());
    }
    if modifiers.contains(KeyModifiers::SUPER) {
        out.push("super".to_string());
    }
    if modifiers.contains(KeyModifiers::HYPER) {
        out.push("hyper".to_string());
    }
    if modifiers.contains(KeyModifiers::META) {
        out.push("meta".to_string());
    }
    out
}

pub struct TerminalSession {
    terminal: LiveTerminal,
    keyboard_enhancements_active: bool,
    tmux_keys: TmuxExtendedKeysGuard,
    restored: bool,
}

impl TerminalSession {
    pub fn enter() -> anyhow::Result<Self> {
        // Prefer CSI-u modified-key reporting inside tmux so Shift+Enter is
        // distinguishable from Enter (crossterm understands CSI 13;2u, but drops
        // the default xterm form CSI 27;2;13~). Existing panes only pick this up
        // after a respawn, so we may re-exec once via tmux.
        // Best effort: when the respawn cannot happen, run without enhanced
        // keys (Ctrl+J still inserts newlines) rather than refusing to start.
        // The terminal is not in the alternate screen yet, so the note stays in
        // the scrollback to explain why Shift+Enter behaves like Enter.
        if let Err(err) = tmux_ensure_extended_keys_for_shift_enter() {
            eprintln!("roder: could not enable tmux extended keys: {err}");
        }
        let tmux_keys = TmuxExtendedKeysGuard::apply();
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        execute!(
            stdout,
            EnterAlternateScreen,
            EnableBracketedPaste,
            EnableMouseCapture,
            EnableFocusChange,
        )?;
        let keyboard_enhancements_active = push_keyboard_enhancements(&mut stdout)?;
        let terminal = Terminal::new(CrosstermBackend::new(stdout))?;
        Ok(Self {
            terminal,
            keyboard_enhancements_active,
            tmux_keys,
            restored: false,
        })
    }

    pub fn terminal_mut(&mut self) -> &mut LiveTerminal {
        &mut self.terminal
    }

    pub fn restore(&mut self) -> anyhow::Result<()> {
        if self.restored {
            return Ok(());
        }
        disable_raw_mode()?;
        execute!(
            self.terminal.backend_mut(),
            DisableBracketedPaste,
            DisableMouseCapture,
            DisableFocusChange,
        )?;
        pop_keyboard_enhancements(
            self.terminal.backend_mut(),
            self.keyboard_enhancements_active,
        )?;
        execute!(self.terminal.backend_mut(), LeaveAlternateScreen)?;
        self.terminal.show_cursor()?;
        self.tmux_keys.restore();
        self.restored = true;
        Ok(())
    }
}

#[cfg(any(not(windows), test))]
pub(crate) fn keyboard_enhancement_flags() -> KeyboardEnhancementFlags {
    KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
        | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES
        // Cmd isn't in SGR mouse reports. Track its separate press and release.
        | KeyboardEnhancementFlags::REPORT_EVENT_TYPES
        // Without REPORT_ALTERNATE_KEYS, terminals that fully implement the Kitty
        // keyboard protocol (e.g. Ghostty) report shifted keys as the base key plus a
        // SHIFT modifier and omit the shifted codepoint. crossterm can only recover the
        // actual character (uppercase letters, shifted symbols like `$`) when the
        // alternate/shifted keycode is present, so request it here.
        | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
}

#[cfg(not(windows))]
fn push_keyboard_enhancements<W: io::Write>(writer: &mut W) -> io::Result<bool> {
    execute!(
        writer,
        PushKeyboardEnhancementFlags(keyboard_enhancement_flags())
    )?;
    Ok(true)
}

#[cfg(windows)]
fn push_keyboard_enhancements<W: io::Write>(_writer: &mut W) -> io::Result<bool> {
    Ok(false)
}

#[cfg(not(windows))]
fn pop_keyboard_enhancements<W: io::Write>(writer: &mut W, active: bool) -> io::Result<()> {
    if active {
        execute!(writer, PopKeyboardEnhancementFlags)?;
    }
    Ok(())
}

#[cfg(windows)]
fn pop_keyboard_enhancements<W: io::Write>(_writer: &mut W, _active: bool) -> io::Result<()> {
    Ok(())
}
