use super::sidebar::{Bookmark, ThreadKey};
use super::*;
use roder_tui::{NativeThreadAction as Action, NativeThreadOutcome as Outcome};

impl Workspace {
    pub(super) fn action_error(message: &str, w: &mut Window, cx: &mut Context<Self>) {
        drop(w.prompt(
            PromptLevel::Warning,
            "Could not update thread",
            Some(message),
            &[PromptButton::ok("OK")],
            cx,
        ));
    }

    pub(super) fn move_to_folder(
        &mut self,
        id: usize,
        item: Bookmark,
        path: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let destination = Target::local(path);
        let Target::Local(path) = &destination else {
            return;
        };
        let Some(dir) = path
            .to_str()
            .filter(|_| path.is_absolute() && path.is_dir())
        else {
            return Self::action_error("Choose a valid project folder.", w, cx);
        };
        if !self
            .projects
            .iter()
            .any(|p| p.id == id && p.target != destination && matches!(p.target, Target::Local(_)))
        {
            return Self::action_error("Choose a different local project.", w, cx);
        }
        self.thread_operation(id, item, Action::Move(dir.to_owned()), w, cx);
    }

    pub(super) fn remove_from_list(
        &mut self,
        id: usize,
        item: Bookmark,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.projects.iter().find(|p| p.id == id) else {
            return;
        };
        if self.pending_threads.contains(&(id, item.key.clone())) {
            return;
        }
        let target = p.target.clone();
        if let Err(err) = self.retire_sidebar_thread(&target, &item, true, None) {
            return Self::action_error(&err.to_string(), w, cx);
        }
        self.detach_saved_thread(&target, &item.key, w, cx);
        self.persist();
        cx.notify();
    }

    pub(super) fn thread_operation(
        &mut self,
        id: usize,
        item: Bookmark,
        action: Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.projects.iter().find(|p| p.id == id) else {
            return;
        };
        let target = p.target.clone();
        let (backend, _) = item.key.pair();
        let attached = self.attached_thread(id, &item.thread());
        if attached.is_none() && backend == "pi" && matches!(action, Action::Rename(_)) {
            return Self::action_error("Open the Pi thread before renaming it.", w, cx);
        }
        if matches!(action, Action::Archive | Action::Delete | Action::Move(_)) {
            if self.tabs.iter().any(|tab| {
                tab.project_id == id
                    && ThreadKey::for_tab(tab).as_ref() == Some(&item.key)
                    && tab.frame.as_ref().is_none_or(|f| {
                        f.working
                            || !f.queued.is_empty()
                            || f.queue_edit.is_some()
                            || f.queue_edit_uncertain
                    })
            }) {
                return Self::action_error(
                    "Wait for the turn and queued messages to finish first.",
                    w,
                    cx,
                );
            }
            if matches!(action, Action::Archive)
                && (attached
                    .and_then(|t| t.saved.as_ref())
                    .is_some_and(SavedTab::has_draft)
                    || self
                        .drafts
                        .iter()
                        .any(|s| matches_saved(s, &target, &item.key) && s.has_draft()))
            {
                return Self::action_error(
                    "Send or clear the draft before archiving this thread.",
                    w,
                    cx,
                );
            }
        }
        // Use a history channel bound to this project and backend. Switching
        // tabs while the RPC is pending must not redirect a mutation.
        let Some(tab) = attached.or_else(|| {
            self.tabs.iter().find(|t| {
                t.project_id == id && t.frame.as_ref().is_some_and(|f| f.backend == backend)
            })
        }) else {
            return Self::action_error("Open a thread on this backend and try again.", w, cx);
        };
        let Content::Chat { refresh, .. } = &tab.content else {
            return;
        };
        let worker = refresh.clone();
        if !self.pending_threads.insert((id, item.key.clone())) {
            return;
        }
        let destination = match &action {
            Action::Move(path) => Some(Target::Local(path.into())),
            _ => None,
        };
        cx.spawn_in(w, async move |this, cx| {
            let (backend, thread) = item.key.pair();
            let result = worker.perform(backend, thread, action).await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.pending_threads.remove(&(id, item.key.clone()));
                match result {
                    Ok(Outcome::Renamed(name)) => {
                        app.renamed_thread(&target, &item.key, name, w, cx)
                    }
                    Ok(Outcome::Forked(child) | Outcome::ProjectOpened(child)) => {
                        app.open_history_thread(id, &child, w, cx)
                    }
                    Ok(Outcome::Archived | Outcome::Deleted | Outcome::Moved) => {
                        app.retire_thread(&target, &item, destination.as_ref(), w, cx);
                    }
                    // The refresh below reloads the schedule.
                    Ok(Outcome::AutomationsUpdated) => {}
                    Err(message) => Self::action_error(&message, w, cx),
                }
                app.refresh_project(&target);
                app.persist();
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn refresh_project(&mut self, target: &Target) {
        if let Some(p) = self.projects.iter().find(|p| &p.target == target) {
            self.refresh_project_history(p.id);
        }
    }

    pub(super) fn refresh_project_history(&mut self, id: usize) {
        if let Some(p) = self.projects.iter_mut().find(|p| p.id == id)
            && let Some(tab) = self
                .tabs
                .iter()
                .filter(|t| t.project_id == id && !t.is_terminal() && t.error.is_none())
                .min_by_key(|t| t.id != p.selected)
            && let Content::Chat { refresh, .. } = &tab.content
        {
            p.history_owner = tab.id;
            p.loading = true;
            p.error = None;
            refresh.request();
        }
    }

    fn renamed_thread(
        &mut self,
        target: &Target,
        key: &ThreadKey,
        title: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (backend, thread) = key.pair();
        if let Some(project) = self.projects.iter_mut().find(|p| &p.target == target) {
            for tab in &self.tabs {
                if tab.project_id == project.id && ThreadKey::for_tab(tab).as_ref() == Some(key) {
                    tab.send(NativeInput::ThreadRenamed {
                        backend: backend.into(),
                        thread: thread.into(),
                        title: title.clone(),
                    });
                }
            }
            if let Some(record) = Arc::make_mut(&mut project.history)
                .iter_mut()
                .find(|t| t.backend == backend && t.id == thread)
            {
                record.title.clone_from(&title);
            }
        }
        if let Err(err) = self.rename_sidebar_thread(target, key, &title) {
            Self::action_error(&err.to_string(), w, cx);
        }
    }

    fn detach_saved_thread(
        &mut self,
        target: &Target,
        key: &ThreadKey,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.projects.iter_mut().find(|p| &p.target == target) else {
            return;
        };
        let project = p.id;
        let (backend, thread) = key.pair();
        p.history = p
            .history
            .iter()
            .filter(|t| t.backend != backend || t.id != thread)
            .cloned()
            .collect();
        self.sidebar_cursor = None;
        let ids: Vec<_> = self
            .tabs
            .iter()
            .filter(|t| t.project_id == project && ThreadKey::for_tab(t).as_ref() == Some(key))
            .map(|t| t.id)
            .collect();
        if !ids.is_empty()
            && !self
                .tabs
                .iter()
                .any(|t| t.project_id == project && !ids.contains(&t.id))
        {
            // Closing the final thread leaves the project at its welcome screen.
            let previous = (self.active_project_id() != project).then_some(self.active);
            self.add(project, None, w, cx);
            if let Some(id) = previous {
                self.select_thread(id);
            }
        }
        for id in ids {
            self.remove(id);
        }
    }

    fn retire_thread(
        &mut self,
        target: &Target,
        item: &Bookmark,
        destination: Option<&Target>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.detach_saved_thread(target, &item.key, w, cx);
        // Closing a tab can park its draft. Carry it to the destination only
        // after the server accepts the move. Never touch other project drafts.
        for collection in [&mut self.closed, &mut self.drafts] {
            collection.retain_mut(|saved| {
                if !matches_saved(saved, target, &item.key) {
                    return true;
                }
                if let Some(Target::Local(path)) = destination {
                    saved.folder = Some(path.clone());
                    return true;
                }
                false
            });
        }
        if let Err(err) = self.retire_sidebar_thread(target, item, false, destination) {
            Self::action_error(&err.to_string(), w, cx);
        }
        if let Err(err) =
            self.labels
                .retire(self.dir.parent().unwrap(), target, &item.key, destination)
        {
            Self::action_error(&err.to_string(), w, cx);
        }
        if let Some(destination) = destination {
            self.refresh_project(destination);
        }
    }
}

fn matches_saved(saved: &SavedTab, target: &Target, key: &ThreadKey) -> bool {
    let (backend, thread) = key.pair();
    saved.backend == backend && saved.thread == thread && saved.belongs_to(target)
}
