use super::*;
use crate::roadmap::{RoadmapModeState, RoadmapPaneFocus};

impl RoadmapModeState {
    pub(super) fn native_panel(&self, events: &[String]) -> NativePanel {
        use RoadmapPaneFocus::*;
        let document = self.selected_document.as_ref();
        let task = document.and_then(|d| {
            d.tasks
                .iter()
                .find(|t| Some(&t.id) == self.focused_task_id.as_ref())
        });
        let mut description = String::new();
        let mut selected = usize::MAX;
        let rows: Vec<String> = match self.focused_pane {
            Plans => self
                .documents
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    if document.is_some_and(|current| current.id == d.id) {
                        selected = i;
                    }
                    format!(
                        "{} · {} completed / {}",
                        d.title,
                        d.checked_tasks,
                        d.checked_tasks + d.unchecked_tasks
                    )
                })
                .collect(),
            Tasks => document
                .into_iter()
                .flat_map(|d| &d.tasks)
                .enumerate()
                .map(|(i, t)| {
                    if Some(&t.id) == self.focused_task_id.as_ref() {
                        selected = i;
                    }
                    format!("{}  {}", if t.checked { "✓" } else { "○" }, t.heading)
                })
                .collect(),
            Agents => self
                .attached_threads
                .iter()
                .enumerate()
                .map(|(i, a)| {
                    if Some(&a.thread_id) == self.selected_thread_id.as_ref() {
                        selected = i;
                    }
                    format!(
                        "{} · {}",
                        short_id(&a.thread_id),
                        a.status.as_deref().unwrap_or("attached")
                    )
                })
                .collect(),
            TaskDetail => {
                if let Some(t) = task {
                    description = format!(
                        "{}\n{}\n{}",
                        t.heading,
                        t.paths.join("\n"),
                        t.run_blocks.join("\n")
                    );
                }
                Vec::new()
            }
            Validation => {
                description = self
                    .validation_diagnostics
                    .iter()
                    .map(|d| format!("{} · {}", d.path.display(), d.message))
                    .collect::<Vec<_>>()
                    .join("\n");
                Vec::new()
            }
            Activity => {
                description = events.join("\n");
                Vec::new()
            }
        };
        NativePanel::new(
            format!("Roadmap · {} · {}", self.label(), self.focused_pane.label()),
            description,
            rows,
            selected,
        )
        .keys(&[
            ("Previous pane", KeyCode::BackTab),
            ("Next pane", KeyCode::Tab),
            ("Validate", KeyCode::Char('v')),
            ("Spawn worker", KeyCode::Char('s')),
            ("Fan out workers", KeyCode::Char('S')),
            (
                if self.focused_pane == Agents {
                    "Monitor worker"
                } else {
                    "Execute task"
                },
                KeyCode::Enter,
            ),
        ])
    }

    pub(super) fn select_native(&mut self, index: usize) -> anyhow::Result<()> {
        match self.focused_pane {
            RoadmapPaneFocus::Plans => self.select_plan_at(index)?,
            RoadmapPaneFocus::Tasks => {
                self.focused_task_id = self
                    .selected_document
                    .as_ref()
                    .and_then(|d| d.tasks.get(index))
                    .map(|t| t.id.clone())
            }
            RoadmapPaneFocus::Agents => {
                self.selected_thread_id = self
                    .attached_threads
                    .get(index)
                    .map(|a| a.thread_id.clone())
            }
            _ => {}
        }
        Ok(())
    }
}
