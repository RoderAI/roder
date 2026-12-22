use std::collections::{HashMap, HashSet};

use roder_protocol::Thread;
use tokio::task::JoinHandle;

use super::*;
use crate::palette::PaletteEntry;

#[derive(Default)]
pub(in crate::app) struct ThreadSwitcher {
    pub(in crate::app) scroll: HashMap<String, usize>,
    pins: HashSet<String>,
    pending: Option<JoinHandle<anyhow::Result<Vec<Thread>>>>,
}

impl ThreadSwitcher {
    pub(super) fn cancel(&mut self) {
        if let Some(task) = self.pending.take() {
            task.abort();
        }
    }

    pub(super) fn loading(&self) -> bool {
        self.pending.is_some()
    }
}

impl Drop for ThreadSwitcher {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn activity(thread: &Thread) -> &str {
    for flag in &thread.status.active_flags {
        match flag.as_str() {
            "approvalRequired" => return "Waiting: approval",
            "userInputRequired" => return "Waiting: input",
            "externalToolPending" => return "Waiting: tool",
            "interrupting" => return "Interrupting",
            _ => {}
        }
    }
    if thread.status.active_turn_id.is_some() {
        return "Running";
    }
    match thread.status.kind.as_str() {
        "idle" => "Idle",
        "completed" => "Completed",
        other => other,
    }
}

fn entries(threads: &[Thread], current: &str, pins: &HashSet<String>) -> Vec<PaletteEntry> {
    let by_id: HashMap<_, _> = threads.iter().map(|t| (t.id.as_str(), t)).collect();
    let mut entries = thread_source(threads).entries();
    for entry in &mut entries {
        let item = &mut entry.item;
        let thread = by_id[item.id.as_str()];
        entry.source_id = "projects".into();
        item.title = item.title.split_whitespace().collect::<Vec<_>>().join(" ");
        if item.title == "Untitled thread" {
            item.title.push_str(&format!(" ({})", short_id(&item.id)));
        }
        item.icon = Some(if pins.contains(&item.id) { '*' } else { '#' });
        let mut details = Vec::new();
        if item.id == current {
            details.push("Current".to_owned());
        }
        details.push(activity(thread).to_owned());
        if let Some(runner) = &thread.runner {
            details.push(format!("{}: {}", runner.provider_id, runner.workspace));
        } else if let Some(fork) = &thread.workspace_fork {
            details.push(fork.provider_id.clone());
            if let Some(branch) = &fork.provenance.branch {
                details.push(branch.clone());
            }
            details.push(fork.workspace.display().to_string());
        } else {
            details.push(thread.cwd.clone());
        }
        if let Some(summary) = item.subtitle.take() {
            item.keywords.push(summary);
        }
        item.subtitle = Some(details.join(" | "));
    }
    entries.sort_by_key(|entry| !pins.contains(&entry.item.id));
    entries
}

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) async fn open_thread_switcher(&mut self) {
        self.close_palette();
        self.show_provider_popup = false;
        self.palette_query.clear();
        self.palette_source_filter = Some("projects".into());
        self.palette_entries.clear();
        self.palette_state = Default::default();
        self.show_palette = true;
        let client = self.client.clone();
        self.switcher.pending = Some(tokio::spawn(async move {
            crate::app::thread_resume::all_threads(&client).await
        }));
    }

    pub(in crate::app) async fn poll_thread_switcher(&mut self) -> bool {
        if !self
            .switcher
            .pending
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
        {
            return false;
        }
        let task = self.switcher.pending.take().expect("checked above");
        if !self.show_palette || self.palette_source_filter.as_deref() != Some("projects") {
            return false;
        }
        match task.await.map_err(anyhow::Error::from).and_then(|r| r) {
            Ok(threads) => {
                self.palette_entries = entries(&threads, &self.thread_id, &self.switcher.pins);
                self.clamp_palette_selection();
            }
            Err(err) => {
                self.close_palette();
                self.record_error(format!("thread/list failed: {err}"));
            }
        }
        true
    }

    pub(super) fn toggle_thread_pin(&mut self) {
        let selected = self.palette_state.selected().unwrap_or_default();
        let Some(id) = self
            .palette_matches()
            .get(selected)
            .map(|m| m.entry.item.id.clone())
        else {
            return;
        };
        let pins = &mut self.switcher.pins;
        if !pins.remove(&id) {
            pins.insert(id.clone());
        }
        for entry in &mut self.palette_entries {
            entry.item.icon = Some(if pins.contains(&entry.item.id) {
                '*'
            } else {
                '#'
            });
        }
        self.palette_entries
            .sort_by_key(|entry| !pins.contains(&entry.item.id));
        let selected = self
            .palette_matches()
            .iter()
            .position(|m| m.entry.item.id == id);
        self.palette_state.select(selected);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{test_app, test_thread_with_items};
    use ratatui::{Terminal, backend::TestBackend};
    use roder_api::forks::{ForkProvenance, ForkStatus, WorkspaceFork};

    #[test]
    fn a_selected_worktree_beyond_the_first_page_is_visible_and_searchable() {
        let mut threads: Vec<_> = (0..20)
            .map(|i| test_thread_with_items(&format!("t-{i}"), vec![]))
            .collect();
        let last = threads.last_mut().unwrap();
        last.name = Some("Patch the index".into());
        last.workspace_fork = Some(WorkspaceFork {
            id: "fork".into(),
            ownership: None,
            provider_id: "git-worktree".into(),
            source_workspace: "/tmp".into(),
            workspace: "/work/tree".into(),
            status: ForkStatus::Active,
            provenance: ForkProvenance {
                branch: Some("fix/search".into()),
                ..ForkProvenance::at(time::OffsetDateTime::UNIX_EPOCH)
            },
            cleanup: Default::default(),
            metadata: Default::default(),
        });
        let mut app = test_app();
        app.palette_entries = entries(&threads, "", &HashSet::new());
        app.palette_source_filter = Some("projects".into());
        app.palette_state.select(Some(19));
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).unwrap();
        terminal
            .draw(|frame| {
                let area = frame.area();
                app.render_palette_popup(frame, area, &mut Default::default());
            })
            .unwrap();
        let buffer = terminal.backend().buffer();
        let screen: String = (0..12)
            .flat_map(|y| (0..80).map(move |x| buffer[(x, y)].symbol()))
            .collect();
        assert!(screen.contains("Patch the index"));
        assert!(screen.contains("git-worktree | fix/search | /work/tree"));
        app.palette_query = "fix/search".into();
        assert_eq!(app.palette_matches().len(), 1);
        assert_eq!(app.palette_matches()[0].entry.item.id, "t-19");
    }
}
