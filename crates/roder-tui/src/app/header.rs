//! The top row: model, folder, turn and context use.

use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::sync::LazyLock;

use super::mouse_layer::{MouseAction, MouseLayer};
use super::*;

/// The home folder as set and as resolved, since saved folders are resolved.
static HOMES: LazyLock<Vec<PathBuf>> = LazyLock::new(|| {
    let home = dirs::home_dir();
    let resolved = home.as_ref().and_then(|home| home.canonicalize().ok());
    home.into_iter().chain(resolved).collect()
});

impl<C: AppClient> TuiApp<C> {
    /// Clicking the model or the reasoning effort opens the menu that changes it.
    pub(in crate::app) fn render_header(
        &self,
        f: &mut Frame<'_>,
        area: Rect,
        mouse: &mut MouseLayer,
    ) {
        let model_label = model_ref_label(self.agent_backend.id(), &self.provider, &self.model);
        let mut left = vec![Span::styled(" roder", self.theme.accent())];
        for (text, style, action) in [
            (model_label, self.theme.text(), MouseAction::OpenModels),
            (
                format!("reasoning {}", self.reasoning_effort),
                self.theme.muted(),
                MouseAction::OpenReasoning,
            ),
        ] {
            left.push(Span::styled("  ", style));
            let label = Span::styled(text, style);
            let button = Rect {
                x: area.x.saturating_add(spans_width(&left) as u16),
                width: label.width() as u16,
                ..area
            };
            mouse.button(button.intersection(area), action);
            left.push(label);
        }
        let team = self
            .team_ui
            .focused_label()
            .map(|label| Span::styled(format!("  {label}"), self.theme.accent_soft()));
        let turn = self
            .active_turn_id
            .as_deref()
            .map(short_id)
            .unwrap_or("idle");
        let right_style = if self.active_turn_id.is_some() {
            self.theme.running()
        } else {
            self.theme.muted()
        };
        let mut right = vec![Span::styled(turn.to_string(), right_style)];
        if let Some(counter) = self.context_window_counter() {
            right.push(Span::styled(" ", self.theme.text()));
            right.extend(counter.spans(self.theme));
        }
        // The folder gives way first. The context counter must stay at the edge.
        let taken = spans_width(&left) + team.as_ref().map_or(0, Span::width) + spans_width(&right);
        let room = usize::from(area.width).saturating_sub(taken + 3);
        if let Some(folder) = &self.thread_checkout
            && let Some(folder) = fit_folder(&folder_from_home(folder, &HOMES), room)
        {
            left.push(Span::styled(format!("  {folder}"), self.theme.muted()));
        }
        left.extend(team);
        let line = line_with_gap(left, right, area.width, self.theme.text());
        f.render_widget(Paragraph::new(line), area);
    }
}

fn folder_from_home(folder: &Path, homes: &[PathBuf]) -> String {
    match homes.iter().find_map(|home| folder.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~{MAIN_SEPARATOR}{}", rest.display()),
        None => folder.display().to_string(),
    }
}

/// Drops leading folders until the rest fits, since the last one says the most.
fn fit_folder(folder: &str, room: usize) -> Option<String> {
    let fits = |text: &str| Span::raw(text).width() <= room;
    if fits(folder) {
        return Some(folder.to_owned());
    }
    folder
        .match_indices(MAIN_SEPARATOR)
        .map(|(at, _)| format!("…{}", &folder[at..]))
        .find(|short| fits(short))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::test_app;
    use ratatui::{Terminal, backend::TestBackend};

    #[cfg(unix)]
    #[test]
    fn folders_are_relative_to_home_and_keep_their_last_part() {
        let homes = [PathBuf::from("/home/pz"), PathBuf::from("/var/home/pz")];
        for (folder, expected) in [
            ("/home/pz", "~"),
            ("/home/pz/w/roder", "~/w/roder"),
            ("/var/home/pz/w", "~/w"),
            ("/home/pzz/w", "/home/pzz/w"),
            ("/", "/"),
        ] {
            assert_eq!(folder_from_home(Path::new(folder), &homes), expected);
        }
        for (room, expected) in [
            (9, Some("~/w/roder")),
            (8, Some("…/roder")),
            (7, Some("…/roder")),
            (6, None),
            (0, None),
        ] {
            assert_eq!(fit_folder("~/w/roder", room).as_deref(), expected, "{room}");
        }
        // Wide characters take two columns.
        assert_eq!(fit_folder("~/w/日本", 7).as_deref(), Some("…/日本"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_folder_replaces_the_thread_id_and_never_moves_the_context_counter() {
        let mut app = test_app();
        app.thread_id = "c5dc7f7f-0000".into();
        app.model_context_window = Some(500_000);
        app.thread_checkout = Some("/srv/a-rather-long-parent-folder/日本/roder".into());
        for width in [40, 70, 90, 160] {
            let mut terminal = Terminal::new(TestBackend::new(width, 1)).unwrap();
            terminal
                .draw(|f| app.render_header(f, f.area(), &mut MouseLayer::default()))
                .unwrap();
            let buffer = terminal.backend().buffer();
            let row = buffer
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            assert!(!row.contains("c5dc7f7f"), "{row}");
            if width >= 90 {
                assert!(row.contains("/roder  "), "{row}");
                assert_eq!(buffer[(width - 1, 0)].symbol(), "│", "{row}");
            }
        }
    }
}
