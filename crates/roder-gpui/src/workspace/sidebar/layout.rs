//! Saved positions use backend + thread id. Live tab ids only last for one launch.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::Path,
    rc::Rc,
};

const FILE: &str = "thread-layouts.json";

#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub(in crate::workspace) struct ThreadKey {
    backend: String,
    thread: String,
}

impl ThreadKey {
    pub(in crate::workspace) fn new(backend: &str, thread: &str) -> Self {
        Self {
            backend: backend.into(),
            thread: thread.into(),
        }
    }

    pub(in crate::workspace) fn for_tab(tab: &Tab) -> Option<Self> {
        let saved = tab.saved.as_ref()?;
        Some(Self::new(&saved.backend, &saved.thread))
    }

    pub(in crate::workspace) fn pair(&self) -> (&str, &str) {
        (&self.backend, &self.thread)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::workspace) struct Bookmark {
    pub key: ThreadKey,
    pub title: String,
}

impl Bookmark {
    // Also available before history refreshes, or for a different backend.
    pub(in crate::workspace) fn thread(&self) -> NativeThread {
        NativeThread {
            checkout: None,
            coordinator: false,
            id: self.key.thread.clone(),
            backend: self.key.backend.clone(),
            title: self.title.clone(),
            attention: None,
            automations: Vec::new(),
            working: false,
            updated_at: 0,
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Layout {
    pub bookmarks: Vec<Bookmark>,
    pub order: Vec<ThreadKey>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<Bookmark>,
}

#[derive(Default)]
pub(in crate::workspace) struct Layouts(Vec<(Target, Layout)>);

impl Layouts {
    pub(in crate::workspace) fn load(dir: &Path) -> Self {
        match std::fs::read(dir.join(FILE)) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(layouts) => return Self(layouts),
                Err(err) => eprintln!("Read Flash thread layouts: {err}"),
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => eprintln!("Read Flash thread layouts: {err}"),
        }
        Self::default()
    }

    pub(super) fn get(&self, target: &Target) -> &Layout {
        static EMPTY: Layout = Layout {
            bookmarks: Vec::new(),
            order: Vec::new(),
            removed: Vec::new(),
        };
        self.0
            .iter()
            .find(|(t, _)| t == target)
            .map_or(&EMPTY, |(_, l)| l)
    }

    pub(super) fn save(
        &mut self,
        dir: &Path,
        target: Target,
        layout: Layout,
    ) -> anyhow::Result<()> {
        // Sidebar edits are infrequent. Keep the historical order out of tabs.json,
        // which is also written on each draft edit.
        let mut entries = self.0.clone();
        entries.retain(|(t, _)| *t != target);
        if layout != Layout::default() {
            entries.push((target, layout));
        }
        session::save_json(dir, FILE, &entries)?;
        self.0 = entries;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Row {
    Section(&'static str),
    Open(usize),
    Recent(usize),
    Saved(usize),
}

type Live = (usize, Option<ThreadKey>);

struct Cached {
    live: Vec<Live>,
    history: Arc<[NativeThread]>,
    rows: Rc<[Row]>,
    grouped: Option<(Vec<usize>, Rc<[Row]>)>,
}

// Group only the picker projection. Cycling, drag ordering and saved
// bookmarks must not change when a pane is replaced or focused.
fn group_panes(rows: &[Row], panes: &[usize]) -> Rc<[Row]> {
    let mut result = Vec::with_capacity(rows.len() + 2);
    result.push(Row::Section("Open panes"));
    result.extend(panes.iter().copied().map(Row::Open));
    let mut heading = Some(Row::Section("Threads"));
    for &row in rows {
        match row {
            Row::Section(_) => heading = Some(row),
            Row::Open(id) if panes.contains(&id) => continue,
            _ => {
                result.extend(heading.take());
                result.push(row);
            }
        }
    }
    result.into()
}

/// Collect automated threads under their own heading. Like the pane group, this
/// only changes what is shown. Bookmarks and manual order return with the thread
/// when its last automation is deleted.
pub(super) fn group_automations(rows: &[Row], automated: impl Fn(Row) -> bool) -> Rc<[Row]> {
    let mut result = vec![Row::Section("Automations")];
    let mut rest = Vec::with_capacity(rows.len());
    let mut heading = None;
    for &row in rows {
        if let Row::Section(_) = row {
            heading = Some(row);
        } else if automated(row) {
            result.push(row);
        } else {
            rest.extend(heading.take());
            rest.push(row);
        }
    }
    // Plain open threads have no heading unless a section comes before them.
    if !matches!(rest.first(), None | Some(Row::Section(_))) {
        result.push(Row::Section("Threads"));
    }
    result.extend(rest);
    result.into()
}

#[derive(Default)]
pub(in crate::workspace) struct RowCache(RefCell<Option<Cached>>);

impl RowCache {
    pub(super) fn grouped(&self, panes: Vec<usize>, rows: Rc<[Row]>) -> Rc<[Row]> {
        let mut cache = self.0.borrow_mut();
        let Some(last) = cache.as_mut() else {
            return rows;
        };
        if let Some((ids, grouped)) = &last.grouped
            && *ids == panes
        {
            return grouped.clone();
        }
        let grouped = group_panes(&rows, &panes);
        last.grouped = Some((panes, grouped.clone()));
        grouped
    }

    pub(super) fn clear(&self) {
        self.0.take();
    }

    pub(super) fn rows(
        &self,
        live: Vec<Live>,
        history: &Arc<[NativeThread]>,
        layout: &Layout,
    ) -> Rc<[Row]> {
        let mut cache = self.0.borrow_mut();
        if let Some(last) = &*cache
            && last.live == live
            && Arc::ptr_eq(history, &last.history)
        {
            return last.rows.clone();
        }
        let rows = layout.rows(&live, history);
        *cache = Some(Cached {
            live,
            history: history.clone(),
            rows: rows.clone(),
            grouped: None,
        });
        rows
    }
}

impl Layout {
    pub(super) fn bookmarked(&self, key: &ThreadKey) -> bool {
        self.bookmarks.iter().any(|b| &b.key == key)
    }

    pub(super) fn toggle(&mut self, item: Bookmark) {
        if self.bookmarked(&item.key) {
            self.bookmarks.retain(|b| b.key != item.key);
        } else {
            self.order.retain(|k| *k != item.key);
            self.bookmarks.push(item);
        }
    }

    /// Returns false if there is no manual order to join.
    pub(super) fn place_first(&mut self, key: &ThreadKey) -> bool {
        if self.order.is_empty() || self.order.contains(key) || self.bookmarked(key) {
            return false;
        }
        self.order.insert(0, key.clone());
        true
    }

    // Rebuild only on attachment, history or preference changes, not on every
    // streaming token. Keep the long tail of history as indices for uniform_list.
    fn rows(&self, live: &[Live], history: &[NativeThread]) -> Rc<[Row]> {
        let pinned = self.bookmarks.len();
        let mut positions: HashMap<_, _> = self
            .bookmarks
            .iter()
            .map(|b| &b.key)
            .chain(&self.order)
            .enumerate()
            .map(|(i, k)| (k.pair(), i))
            .collect();
        let mut placed = vec![None; pinned + self.order.len()];
        let mut attached = Vec::new();
        let mut recent = Vec::new();
        // Keep project history in server order for the welcome screen. Only
        // the sidebar puts open threads in a separate section.
        let mut opened = HashSet::new();
        for (id, key) in live {
            if let Some(key) = key {
                opened.insert(key.pair());
            }
            if let Some(index) = key.as_ref().and_then(|key| positions.remove(&key.pair())) {
                placed[index] = Some(Row::Open(*id));
            } else {
                attached.push(Row::Open(*id));
            }
        }
        for (i, thread) in history.iter().enumerate() {
            let key = (thread.backend.as_str(), thread.id.as_str());
            if opened.contains(&key) {
                continue;
            }
            if let Some(index) = positions.remove(&key) {
                placed[index] = Some(Row::Recent(i));
            } else {
                recent.push(Row::Recent(i));
            }
        }
        let mut rows = Vec::new();
        if pinned > 0 {
            rows.push(Row::Section("Bookmarked"));
            for (index, slot) in placed[..pinned].iter().enumerate() {
                rows.push(slot.unwrap_or(Row::Saved(index)));
            }
        }
        let regular = rows.len();
        // A new thread has no key to order by until it attaches. Show it first
        // meanwhile, so it doesn't jump there from below the manual order.
        let attaching = live.iter().take_while(|(_, key)| key.is_none()).count();
        rows.extend(attached.drain(..attaching));
        rows.extend(placed[pinned..].iter().flatten().copied());
        rows.extend(attached);
        // Keep manually reordered history under one heading. A recent thread
        // explicitly placed between open threads stays in that position.
        let split = rows[regular..]
            .iter()
            .rposition(|r| matches!(r, Row::Open(_)))
            .map_or(regular, |i| regular + i + 1);
        if split < rows.len() || !recent.is_empty() {
            rows.insert(split, Row::Section("Recent"));
        }
        if pinned > 0 && split > regular {
            rows.insert(regular, Row::Section("Threads"));
        }
        rows.extend(recent);
        rows.into()
    }

    pub(super) fn move_to(
        &mut self,
        item: Bookmark,
        to: &ThreadKey,
        mut regular: Vec<ThreadKey>,
    ) -> bool {
        if &item.key == to {
            return false;
        }
        if let Some(dest) = self.bookmarks.iter().position(|b| &b.key == to) {
            self.bookmarks.retain(|b| b.key != item.key);
            self.order.retain(|k| *k != item.key);
            self.bookmarks.insert(dest, item);
            return true;
        }
        let Some(dest) = regular.iter().position(|k| k == to) else {
            return false;
        };
        let was_pinned = self.bookmarked(&item.key);
        if was_pinned {
            self.bookmarks.retain(|b| b.key != item.key);
        } else if let Some(index) = regular.iter().position(|key| key == &item.key) {
            regular.remove(index);
        } else {
            return false;
        }
        let insert = dest + usize::from(was_pinned);
        regular.insert(insert, item.key);
        // Save only the affected prefix. Unseen threads (e.g. history still
        // loading) retain their relative order, and new history stays recent.
        regular.truncate(self.order.len().max(insert + 1));
        let prefix: std::collections::HashSet<_> = regular.iter().collect();
        self.order.retain(|k| !prefix.contains(k));
        regular.append(&mut self.order);
        self.order = regular;
        true
    }
}

#[cfg(test)]
mod tests;
