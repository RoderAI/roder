use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};
use roder_api::dynamic_workflows::{WorkflowAgentRun, WorkflowPhase, WorkflowRun};

use super::super::mouse_layer::{Dismiss, MenuList, MouseAction, MouseLayer, wrapped_rows};
use super::super::{Theme, centered_rect, short_id, truncate};
use super::render::{footer_buttons, status_label};
use super::state::WorkflowUiState;

pub(super) fn render_detail(
    f: &mut Frame<'_>,
    area: Rect,
    state: &WorkflowUiState,
    run_id: &str,
    theme: Theme,
    mouse: &mut MouseLayer,
) {
    let dialog_area = centered_rect(area, area.width.min(104), area.height.min(28));
    f.render_widget(Clear, dialog_area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(theme.border_type)
        .border_style(theme.dialog())
        .style(theme.dialog_surface())
        .title(Span::styled(" workflow detail ", theme.accent()));
    let inner = block.inner(dialog_area);
    f.render_widget(block, dialog_area);
    let text = state
        .runs
        .get(run_id)
        .map(|run| detail_lines(run, state.detail_selected, theme))
        .unwrap_or_else(|| Text::from(Line::from(Span::styled("Run not loaded.", theme.muted()))));
    let heights = text
        .lines
        .iter()
        .map(|line| wrapped_rows(line, inner.width))
        .collect::<Vec<_>>();
    f.render_widget(
        Paragraph::new(text)
            .style(theme.dialog_surface())
            .wrap(Wrap { trim: false }),
        inner,
    );
    render_detail_footer(f, dialog_area, theme);
    mouse.modal(
        f,
        dialog_area,
        theme,
        format!("workflow {run_id}"),
        Dismiss::Outside(MouseAction::key(KeyCode::Esc)),
    );
    footer_buttons(f, dialog_area, mouse);
    if let Some(run) = state.runs.get(run_id) {
        // Registered as the wheel's target even when every row is scrolled out of view.
        mouse.list(inner, MenuList::WorkflowDetail, 0, 0, |_| 0);
        for (line, item) in detail_items(run, state.detail_selected) {
            let y = inner.y + heights[..line].iter().sum::<u16>();
            let row = Rect::new(inner.x, y, inner.width, heights[line]);
            if row.bottom() <= inner.bottom() {
                mouse.row(row, MenuList::WorkflowDetail, item);
            }
        }
    }
}

/// `(line, item)` for each selectable phase and agent that [`detail_lines`] lists.
fn detail_items(run: &WorkflowRun, selected: usize) -> impl Iterator<Item = (usize, usize)> {
    let phases = run.phases.len();
    let agents = visible_agents(run, selected);
    let first_agent = FIRST_PHASE_LINE + phases + 2 + usize::from(agents.start > 0);
    (0..phases)
        .map(|phase| (FIRST_PHASE_LINE + phase, phase))
        .chain(
            agents
                .enumerate()
                .map(move |(row, agent)| (first_agent + row, phases + agent)),
        )
}

const FIRST_PHASE_LINE: usize = 6;

/// A window of agents that follows the selection.
fn visible_agents(run: &WorkflowRun, selected: usize) -> std::ops::Range<usize> {
    let start = selected
        .checked_sub(run.phases.len())
        .map_or(0, |index| index.saturating_sub(7));
    start..(start + 8).min(run.agents.len())
}

pub(super) fn detail_lines(run: &WorkflowRun, selected: usize, theme: Theme) -> Text<'static> {
    let mut lines = vec![
        Line::from(vec![
            Span::styled(run.script.name.clone(), theme.strong()),
            Span::styled(
                format!("  {}  {}", short_id(&run.run_id), status_label(run.status)),
                theme.muted(),
            ),
        ]),
        Line::from(Span::styled(run.script.description.clone(), theme.muted())),
        usage_line(run, theme),
        outcome_line(run, theme),
        Line::from(""),
        Line::from(Span::styled("Phases", theme.accent_soft())),
    ];
    for (index, phase) in run.phases.iter().enumerate() {
        lines.push(phase_line(phase, selected == index, theme));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled("Agents", theme.accent_soft())));
    append_agent_rows(run, selected, theme, &mut lines);
    append_selected_detail(run, selected, theme, &mut lines);
    Text::from(lines)
}

fn usage_line(run: &WorkflowRun, theme: Theme) -> Line<'static> {
    let summary = run.summary();
    let usage = summary.usage.map_or_else(
        || "no tokens yet".to_string(),
        |usage| format!("{} tokens", usage.total_tokens),
    );
    let mut spans = vec![
        Span::styled("Usage ", theme.accent_soft()),
        Span::styled(usage, theme.text()),
    ];
    if let Some(elapsed) = summary.elapsed_ms {
        spans.push(Span::styled(" · ", theme.subtle()));
        spans.push(Span::styled(elapsed_label(elapsed), theme.muted()));
    }
    Line::from(spans)
}

/// Why the run is waiting, what went wrong, or the start of its report.
fn outcome_line(run: &WorkflowRun, theme: Theme) -> Line<'static> {
    let (text, style) = match (&run.error, &run.pause_reason, &run.report) {
        (Some(error), _, _) => (error, theme.error()),
        (None, Some(reason), _) => (reason, theme.shell()),
        (None, None, Some(report)) => (report, theme.text()),
        _ => return Line::from(""),
    };
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    Line::from(Span::styled(truncate(&text, 98), style))
}

fn phase_line(phase: &WorkflowPhase, selected: bool, theme: Theme) -> Line<'static> {
    let style = if selected {
        theme.selected()
    } else {
        theme.text()
    };
    Line::from(vec![
        Span::styled("  ", theme.subtle()),
        Span::styled(
            format!("{:<10}", format!("{:?}", phase.status)),
            theme.muted(),
        ),
        Span::styled(phase.name.clone(), style),
        Span::styled(
            format!(
                "  agents queued {} done {} failed {}",
                phase.queued_agents, phase.completed_agents, phase.failed_agents
            ),
            theme.muted(),
        ),
    ])
}

fn append_agent_rows(
    run: &WorkflowRun,
    selected: usize,
    theme: Theme,
    lines: &mut Vec<Line<'static>>,
) {
    let selected_agent = selected.checked_sub(run.phases.len());
    let std::ops::Range { start, end } = visible_agents(run, selected);
    if start > 0 {
        lines.push(Line::from(Span::styled(
            format!("  {} earlier agents", start),
            theme.subtle(),
        )));
    }
    for (agent_index, agent) in run.agents.iter().enumerate().take(end).skip(start) {
        lines.push(agent_line(
            agent,
            selected_agent == Some(agent_index),
            theme,
        ));
    }
    if end < run.agents.len() {
        lines.push(Line::from(Span::styled(
            format!("  {} more agents", run.agents.len() - end),
            theme.subtle(),
        )));
    }
}

fn agent_line(agent: &WorkflowAgentRun, selected: bool, theme: Theme) -> Line<'static> {
    let style = if selected {
        theme.selected()
    } else {
        theme.text()
    };
    Line::from(vec![
        Span::styled("  ", theme.subtle()),
        Span::styled(
            format!("{:<10}", format!("{:?}", agent.status)),
            theme.muted(),
        ),
        Span::styled(format!("{} ", agent.agent_id), style),
        Span::styled(truncate(&agent.description, 62), theme.muted()),
    ])
}

fn append_selected_detail(
    run: &WorkflowRun,
    selected: usize,
    theme: Theme,
    lines: &mut Vec<Line<'static>>,
) {
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Selected detail",
        theme.accent_soft(),
    )));
    if let Some(phase) = run.phases.get(selected) {
        lines.push(Line::from(vec![
            Span::styled("Phase ", theme.muted()),
            Span::styled(phase.phase_id.clone(), theme.text()),
            Span::styled(format!("  {:?}", phase.status), theme.muted()),
        ]));
        if let Some(description) = &phase.description {
            lines.push(Line::from(Span::styled(
                truncate(description, 180),
                theme.text(),
            )));
        }
        return;
    }
    let Some(agent) = selected
        .checked_sub(run.phases.len())
        .and_then(|index| run.agents.get(index))
    else {
        lines.push(Line::from(Span::styled(
            "Select a phase or agent with j/k.",
            theme.muted(),
        )));
        return;
    };
    lines.push(Line::from(vec![
        Span::styled("Agent ", theme.muted()),
        Span::styled(agent.agent_id.clone(), theme.text()),
        Span::styled(format!("  phase {}", agent.phase_id), theme.muted()),
    ]));
    lines.push(Line::from(Span::styled(
        format!(
            "{} · model {} · thread {}",
            if agent.readonly {
                "read-only"
            } else {
                "can edit"
            },
            agent.model.as_deref().unwrap_or("session"),
            agent.thread_id.as_deref().unwrap_or("pending")
        ),
        theme.muted(),
    )));
    if let Some(usage) = &agent.usage {
        lines.push(Line::from(Span::styled(
            format!(
                "usage {} prompt + {} completion = {} total",
                usage.prompt_tokens, usage.completion_tokens, usage.total_tokens
            ),
            theme.muted(),
        )));
    }
    if let Some(answer) = &agent.answer {
        let answer = answer.split_whitespace().collect::<Vec<_>>().join(" ");
        lines.push(Line::from(Span::styled(
            truncate(&answer, 280),
            theme.text(),
        )));
    }
    if let Some(error) = &agent.error {
        lines.push(Line::from(Span::styled(
            truncate(error, 180),
            theme.error(),
        )));
    }
}

fn render_detail_footer(f: &mut Frame<'_>, dialog_area: Rect, theme: Theme) {
    let footer = Rect::new(
        dialog_area.x.saturating_add(2),
        dialog_area
            .y
            .saturating_add(dialog_area.height.saturating_sub(1)),
        dialog_area.width.saturating_sub(4),
        1,
    );
    f.render_widget(
        Paragraph::new("j/k select · b back · p pause · u resume · s stop · v save · Esc close")
            .style(theme.muted()),
        footer,
    );
}

fn elapsed_label(ms: u64) -> String {
    let secs = ms / 1000;
    if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m {}s", secs / 60, secs % 60)
    }
}
