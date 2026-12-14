use super::layout::Layout;
use super::*;

impl Layout {
    pub(super) fn visible_history(&self, history: Arc<[NativeThread]>) -> Arc<[NativeThread]> {
        if self.removed.is_empty() {
            return history;
        }
        let hidden: std::collections::HashSet<_> =
            self.removed.iter().map(|b| b.key.pair()).collect();
        history
            .iter()
            .filter(|t| !hidden.contains(&(t.backend.as_str(), t.id.as_str())))
            .cloned()
            .collect()
    }

    fn forget(&mut self, key: &ThreadKey) {
        self.bookmarks.retain(|b| &b.key != key);
        self.order.retain(|k| k != key);
        self.removed.retain(|b| &b.key != key);
    }
}

impl Workspace {
    pub(super) fn sync_bookmark_titles(&mut self, target: &Target, threads: &[NativeThread]) {
        if self.thread_layouts.get(target).bookmarks.is_empty() {
            return;
        }
        if let Err(err) = self.edit_layout(target, |layout| {
            for item in &mut layout.bookmarks {
                if let Some(thread) = threads
                    .iter()
                    .find(|t| (t.backend.as_str(), t.id.as_str()) == item.key.pair())
                {
                    item.title.clone_from(&thread.title);
                }
            }
        }) {
            eprintln!("Could not update bookmark titles: {err}");
        }
    }

    pub(in crate::workspace) fn removed_threads(&self, target: &Target) -> &[Bookmark] {
        &self.thread_layouts.get(target).removed
    }

    fn edit_layout(
        &mut self,
        target: &Target,
        edit: impl FnOnce(&mut Layout),
    ) -> anyhow::Result<()> {
        let mut layout = self.thread_layouts.get(target).clone();
        edit(&mut layout);
        if &layout != self.thread_layouts.get(target) {
            self.thread_layouts
                .save(&self.dir, target.clone(), layout)?;
            if let Some(project) = self.projects.iter().find(|p| &p.target == target) {
                project.rows.clear();
                if project.id == self.active_project_id() {
                    self.sidebar_cursor = None;
                }
            }
        }
        Ok(())
    }

    pub(in crate::workspace) fn restore_thread(
        &mut self,
        id: usize,
        key: &ThreadKey,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(target) = self
            .projects
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.target.clone())
        else {
            return;
        };
        if let Err(err) =
            self.edit_layout(&target, |layout| layout.removed.retain(|b| &b.key != key))
        {
            Self::action_error(&err.to_string(), w, cx);
        } else {
            self.refresh_project(&target);
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }

    pub(in crate::workspace) fn rename_sidebar_thread(
        &mut self,
        target: &Target,
        key: &ThreadKey,
        title: &str,
    ) -> anyhow::Result<()> {
        self.edit_layout(target, |layout| {
            for item in layout
                .bookmarks
                .iter_mut()
                .chain(&mut layout.removed)
                .filter(|b| &b.key == key)
            {
                title.clone_into(&mut item.title);
            }
        })
    }

    pub(in crate::workspace) fn retire_sidebar_thread(
        &mut self,
        target: &Target,
        item: &Bookmark,
        hide: bool,
        destination: Option<&Target>,
    ) -> anyhow::Result<()> {
        let pinned = self.thread_layouts.get(target).bookmarked(&item.key);
        self.edit_layout(target, |layout| {
            layout.forget(&item.key);
            if hide {
                layout.removed.push(item.clone());
            }
        })?;
        if let Some(destination) = destination {
            self.edit_layout(destination, |layout| {
                layout.forget(&item.key);
                if pinned {
                    layout.bookmarks.push(item.clone());
                }
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, Bookmark, Layout, Layouts, Target, ThreadKey};

    #[test]
    fn hiding_is_local_to_one_backend_and_survives_reopening_flash() {
        let dir = tempfile::tempdir().unwrap();
        let target = Target::local(dir.path().to_owned());
        let item = Bookmark {
            key: ThreadKey::new("roder", "1"),
            title: "One".into(),
        };
        let other = Bookmark {
            key: ThreadKey::new("pi", "1"),
            title: "Other".into(),
        };
        let history: Arc<[_]> = vec![item.thread(), other.thread()].into();
        let mut layout = Layout::default();
        layout.toggle(item.clone());
        layout.forget(&item.key);
        layout.removed.push(item.clone());
        Layouts::default()
            .save(dir.path(), target.clone(), layout)
            .unwrap();
        let mut restored = Layouts::load(dir.path()).get(&target).clone();
        assert!(!restored.bookmarked(&item.key));
        assert_eq!(
            &*restored.visible_history(history.clone()),
            &[other.thread()]
        );
        restored.forget(&item.key);
        assert!(Arc::ptr_eq(
            &history,
            &restored.visible_history(history.clone())
        ));
    }
}
