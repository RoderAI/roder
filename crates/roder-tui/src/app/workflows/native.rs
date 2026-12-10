use super::state::{WorkflowPanel, WorkflowUiState};
use crate::app::NativePanel;
use crossterm::event::KeyCode;

impl WorkflowUiState {
    pub(in crate::app) fn select_native(&mut self, index: usize) -> bool {
        if matches!(self.panel, WorkflowPanel::Detail(_)) {
            self.detail_selected = index;
            false
        } else {
            self.selected = index;
            true
        }
    }
    pub(in crate::app) fn native(&self) -> Option<NativePanel> {
        if let Some(a) = &self.approval {
            let description = if a.show_script {
                a.run.script.body.as_deref().unwrap_or(&a.prompt)
            } else {
                &a.prompt
            };
            return Some(
                NativePanel::new(&a.run.script.name, description, [], usize::MAX)
                    .for_request(a.approval_id.clone())
                    .keys(&[
                        ("Run once", KeyCode::Char('y')),
                        ("Always allow this script", KeyCode::Char('a')),
                        ("View script", KeyCode::Char('v')),
                        ("Edit prompt", KeyCode::Char('e')),
                        ("Deny", KeyCode::Char('n')),
                    ]),
            );
        }
        let panel = match &self.panel {
            WorkflowPanel::Hidden => return None,
            WorkflowPanel::List => NativePanel::new(
                "Workflows",
                "",
                self.run_summaries()
                    .iter()
                    .map(|s| format!("{} · {:?}", s.title, s.status)),
                self.selected,
            ),
            WorkflowPanel::Detail(id) => {
                let run = self.runs.get(id)?;
                NativePanel::new(
                    &run.script.name,
                    run.summary
                        .as_ref()
                        .and_then(|s| s.report_preview.as_deref())
                        .unwrap_or_default(),
                    run.phases
                        .iter()
                        .map(|p| format!("{} · {:?}", p.name, p.status))
                        .chain(
                            run.agents
                                .iter()
                                .map(|a| format!("{} · {:?}", a.description, a.status)),
                        ),
                    self.detail_selected,
                )
                .keys(&[
                    ("Restart selected agent", KeyCode::Char('x')),
                    ("All workflows", KeyCode::Backspace),
                ])
            }
        };
        Some(panel.keys(&[
            ("Refresh", KeyCode::Char('r')),
            ("Pause", KeyCode::Char('p')),
            ("Resume", KeyCode::Char('u')),
            ("Stop", KeyCode::Char('s')),
            ("Save", KeyCode::Char('v')),
        ]))
    }
}
