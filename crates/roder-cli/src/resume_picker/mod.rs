mod filter;
pub(crate) use filter::normalize_path;

use std::io::{self, Write};

use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};
use crossterm::execute;
use crossterm::style::{
    Attribute, Color, Print, ResetColor, SetAttribute, SetBackgroundColor, SetForegroundColor,
};
use crossterm::terminal::{self, Clear, ClearType};
use roder_protocol::Thread;

use filter::{filtered_threads, fit_line, short_id, thread_line, thread_title};

pub(super) const MAX_VISIBLE_THREADS: usize = 10;
pub(super) const HEADER_ROWS: u16 = 3;
pub(super) const FOOTER_ROWS: u16 = 2;
const ROW_HOT_ACCENT: Color = Color::Rgb {
    r: 46,
    g: 102,
    b: 161,
};
const HEADER_ACCENT: Color = Color::Rgb {
    r: 130,
    g: 210,
    b: 255,
};
const HINT_ACCENT: Color = Color::Rgb {
    r: 140,
    g: 220,
    b: 195,
};

pub fn pick_thread(threads: &[Thread]) -> anyhow::Result<Option<String>> {
    if threads.is_empty() {
        println!("No saved threads found.");
        return Ok(None);
    }

    let mut stdout = io::stdout();
    let start_row = reserve_picker_space(&mut stdout, picker_height(threads.len()))?;
    let raw = RawModeGuard::enter()?;
    execute!(stdout, Hide)?;
    let current_dir = std::env::current_dir()
        .ok()
        .and_then(|dir| dir.to_str().map(str::to_string));
    let mut only_current_directory = false;

    let mut query = String::new();
    let mut selected = 0usize;
    let mut matches = filtered_threads(
        threads,
        &query,
        only_current_directory,
        current_dir.as_deref(),
    );
    render(
        &mut stdout,
        start_row,
        &query,
        threads,
        &matches,
        selected,
        only_current_directory,
    )?;

    let picked = loop {
        let event = match event::read()? {
            Event::Key(key) => Event::Key(roder_tui::key_layout::latin_shortcut(key)),
            other => other,
        };
        match event {
            Event::Key(KeyEvent {
                code: KeyCode::Esc, ..
            }) => break None,
            Event::Key(KeyEvent {
                code: KeyCode::Char('c'),
                modifiers,
                ..
            }) if modifiers.contains(KeyModifiers::CONTROL) => break None,
            Event::Key(KeyEvent {
                code: KeyCode::Enter,
                ..
            }) => {
                let Some(index) = matches.get(selected).copied() else {
                    continue;
                };
                break Some(threads[index].id.clone());
            }
            Event::Key(KeyEvent {
                code: KeyCode::Up, ..
            }) => {
                selected = selected.saturating_sub(1);
            }
            Event::Key(KeyEvent {
                code: KeyCode::Down,
                ..
            }) if selected + 1 < matches.len() => {
                selected += 1;
            }
            Event::Key(KeyEvent {
                code: KeyCode::Char('f'),
                modifiers,
                ..
            }) if modifiers == KeyModifiers::CONTROL => {
                only_current_directory = !only_current_directory;
                matches = filtered_threads(
                    threads,
                    &query,
                    only_current_directory,
                    current_dir.as_deref(),
                );
                selected = 0;
            }
            Event::Key(KeyEvent {
                code: KeyCode::Backspace,
                ..
            }) => {
                query.pop();
                matches = filtered_threads(
                    threads,
                    &query,
                    only_current_directory,
                    current_dir.as_deref(),
                );
                selected = clamp_selection(selected, matches.len());
            }
            Event::Key(KeyEvent {
                code: KeyCode::Char(ch),
                modifiers,
                ..
            }) if modifiers.is_empty() || modifiers == KeyModifiers::SHIFT => {
                query.push(ch);
                matches = filtered_threads(
                    threads,
                    &query,
                    only_current_directory,
                    current_dir.as_deref(),
                );
                selected = clamp_selection(selected, matches.len());
            }
            _ => {}
        }
        selected = clamp_selection(selected, matches.len());
        render(
            &mut stdout,
            start_row,
            &query,
            threads,
            &matches,
            selected,
            only_current_directory,
        )?;
    };

    execute!(
        stdout,
        MoveTo(0, start_row),
        Clear(ClearType::FromCursorDown),
        Show
    )?;
    drop(raw);
    if let Some(thread_id) = picked.as_deref()
        && let Some(thread) = threads.iter().find(|thread| thread.id == thread_id)
    {
        println!(
            "Resuming {} ({})",
            thread_title(thread),
            short_id(&thread.id)
        );
    }
    Ok(picked)
}

fn render(
    stdout: &mut io::Stdout,
    start_row: u16,
    query: &str,
    threads: &[Thread],
    matches: &[usize],
    selected: usize,
    only_current_directory: bool,
) -> anyhow::Result<()> {
    let width = render_width();
    let visible = visible_thread_count(matches.len(), start_row);
    let scroll_start = thread_window_start(selected, matches.len(), visible);
    execute!(
        stdout,
        MoveTo(0, start_row),
        Clear(ClearType::FromCursorDown)
    )?;
    render_header_line(
        stdout,
        start_row,
        &format!(
            "Search saved threads ({}): {query}",
            if only_current_directory {
                "current folder"
            } else {
                "all folders"
            }
        ),
        width,
    )?;
    render_hint_line(
        stdout,
        start_row.saturating_add(1),
        "Enter resume  Esc cancel  Ctrl+F toggle folder scope  Up/Down select",
        width,
    )?;
    render_line(stdout, start_row.saturating_add(2), "", width, false)?;

    if matches.is_empty() {
        render_line(
            stdout,
            start_row.saturating_add(HEADER_ROWS),
            "No matching threads.",
            width,
            false,
        )?;
        stdout.flush()?;
        return Ok(());
    }

    for row in 0..visible {
        let Some(index) = matches.get(scroll_start + row).copied() else {
            break;
        };
        let thread = &threads[index];
        let is_selected = scroll_start + row == selected;
        let mut line = thread_line(thread, width);
        if is_selected {
            line.insert_str(0, "> ");
        } else {
            line.insert_str(0, "  ");
        }
        let line = fit_line(&line, width);
        render_line(
            stdout,
            start_row
                .saturating_add(HEADER_ROWS)
                .saturating_add(row as u16),
            &line,
            width,
            is_selected,
        )?;
    }

    if matches.len() > visible {
        let remaining = matches.len() - visible;
        render_line(
            stdout,
            start_row
                .saturating_add(HEADER_ROWS)
                .saturating_add(visible as u16)
                .saturating_add(1),
            &format!(
                "{remaining} more match{}; keep typing to narrow.",
                if remaining == 1 { "" } else { "es" }
            ),
            width,
            false,
        )?;
    }
    stdout.flush()?;
    Ok(())
}

fn render_line(
    stdout: &mut io::Stdout,
    row: u16,
    text: &str,
    width: usize,
    selected: bool,
) -> anyhow::Result<()> {
    execute!(stdout, MoveTo(0, row), Clear(ClearType::CurrentLine))?;
    if selected {
        execute!(
            stdout,
            SetAttribute(Attribute::Bold),
            SetBackgroundColor(ROW_HOT_ACCENT),
            SetForegroundColor(Color::White),
            SetAttribute(Attribute::Underlined),
        )?;
    } else {
        execute!(stdout, ResetColor, SetAttribute(Attribute::Reset))?;
    }
    execute!(stdout, Print(fit_line(text, width)))?;
    execute!(stdout, SetAttribute(Attribute::Reset), ResetColor)?;
    Ok(())
}

fn render_header_line(
    stdout: &mut io::Stdout,
    row: u16,
    text: &str,
    width: usize,
) -> anyhow::Result<()> {
    execute!(stdout, MoveTo(0, row), Clear(ClearType::CurrentLine))?;
    execute!(
        stdout,
        SetAttribute(Attribute::Bold),
        SetForegroundColor(HEADER_ACCENT)
    )?;
    execute!(
        stdout,
        Print(format!(
            "{}{}",
            text,
            " ".repeat(width.saturating_sub(text.len()))
        ))
    )?;
    execute!(stdout, SetAttribute(Attribute::Reset), ResetColor)?;
    Ok(())
}

fn render_hint_line(
    stdout: &mut io::Stdout,
    row: u16,
    text: &str,
    width: usize,
) -> anyhow::Result<()> {
    execute!(stdout, MoveTo(0, row), Clear(ClearType::CurrentLine))?;
    execute!(
        stdout,
        SetForegroundColor(HINT_ACCENT),
        SetAttribute(Attribute::Italic),
    )?;
    execute!(stdout, Print(fit_line(text, width)))?;
    execute!(stdout, SetAttribute(Attribute::Reset), ResetColor)?;
    Ok(())
}

fn render_width() -> usize {
    let width = terminal::size().map(|(width, _)| width).unwrap_or(80);
    usize::from(width.saturating_sub(1).max(1))
}

fn visible_thread_count(match_count: usize, start_row: u16) -> usize {
    let height = terminal::size().map(|(_, height)| height).unwrap_or(24);
    let available_rows = height
        .saturating_sub(start_row)
        .saturating_sub(HEADER_ROWS)
        .saturating_sub(2);
    let visible_by_height = usize::from(available_rows.max(1));
    match_count.min(MAX_VISIBLE_THREADS).min(visible_by_height)
}

pub(super) fn picker_height(match_count: usize) -> u16 {
    HEADER_ROWS
        .saturating_add(match_count.clamp(1, MAX_VISIBLE_THREADS) as u16)
        .saturating_add(FOOTER_ROWS)
}

fn reserve_picker_space(stdout: &mut io::Stdout, desired_height: u16) -> anyhow::Result<u16> {
    let (_, start_row) = crossterm::cursor::position()?;
    let (_, terminal_height) = terminal::size().unwrap_or((80, 24));
    let desired_height = desired_height.max(1).min(terminal_height.max(1));
    if rows_available_from(start_row, terminal_height) >= desired_height {
        return Ok(start_row);
    }

    for _ in 0..desired_height {
        execute!(stdout, Print("\r\n"))?;
    }
    stdout.flush()?;
    let (_, bottom_row) = crossterm::cursor::position()?;
    Ok(reserved_start_row(bottom_row, desired_height))
}

pub(super) fn rows_available_from(row: u16, terminal_height: u16) -> u16 {
    terminal_height.saturating_sub(row)
}

pub(super) fn reserved_start_row(bottom_row: u16, desired_height: u16) -> u16 {
    bottom_row.saturating_sub(desired_height.saturating_sub(1))
}

fn clamp_selection(selected: usize, match_count: usize) -> usize {
    if match_count == 0 {
        0
    } else {
        selected.min(match_count.saturating_sub(1))
    }
}

fn thread_window_start(selected: usize, match_count: usize, visible: usize) -> usize {
    if match_count <= visible {
        return 0;
    }

    let half_window = visible / 2;
    let max_start = match_count.saturating_sub(visible);
    selected.saturating_sub(half_window).min(max_start)
}

struct RawModeGuard;

impl RawModeGuard {
    fn enter() -> anyhow::Result<Self> {
        terminal::enable_raw_mode()?;
        Ok(Self)
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
        let _ = execute!(io::stdout(), Show);
    }
}
