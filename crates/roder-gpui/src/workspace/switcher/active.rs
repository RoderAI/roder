use super::*;

// Snapshot the choices on open: a turn finishing during keyboard navigation
// must not promote a different thread into the highlighted row.
pub(super) struct Entry {
    id: usize,
    title: String,
    detail: String,
    search: String,
    rank: u8,
}

impl Entry {
    fn new(id: usize, title: String, project: &str, path: &str, status: &str, rank: u8) -> Self {
        let detail = format!("{project} · {status}");
        let search = format!("{title} {detail} {path}").to_lowercase();
        Self {
            id,
            title,
            detail,
            search,
            rank,
        }
    }
}

pub(super) fn results(entries: &[Entry], query: &str) -> Vec<Row> {
    entries
        .iter()
        .filter(|entry| {
            query
                .split_whitespace()
                .all(|word| entry.search.contains(word))
        })
        .map(|entry| {
            (
                Choice::Tab(entry.id),
                entry.title.clone(),
                entry.detail.clone(),
            )
        })
        .collect()
}

impl Workspace {
    pub(in crate::workspace) fn open_active_threads(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = &self.switcher {
            if matches!(s.page, Page::Active(_)) {
                self.dismiss_switcher(window, cx);
            }
            return;
        }
        let mut entries = Vec::with_capacity(self.tabs.len());
        for project in &self.projects {
            let label = project.tab_label(&self.projects);
            let path = project.detail();
            for tab in self.tabs.iter().filter(|tab| tab.project_id == project.id) {
                let working = tab.frame.as_ref().is_some_and(|f| f.working);
                let rank = tabs::thread_priority(tab.alert(), working, tab.id == project.selected);
                entries.push(Entry::new(
                    tab.id,
                    tab.title(),
                    &label,
                    &path,
                    tabs::thread_status(tab),
                    rank,
                ));
            }
        }
        entries.sort_by_key(|entry| (entry.id == self.active, entry.rank));
        self.hide_compact_sidebar(window, cx);
        self.composition = None;
        self.switcher = Some(Switcher {
            page: Page::Active(entries),
            ..Default::default()
        });
        window.focus(&self.focus, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, Entry, results};

    #[test]
    fn search_across_projects_keeps_distinct_threads_and_matches_multiple_terms() {
        let entries = [
            Entry::new(4, "Fix layout".into(), "Desktop", "/code/app", "Working", 1),
            Entry::new(8, "Fix layout".into(), "Mobile", "dev:/src/app", "Draft", 4),
        ];
        let ids = |q| {
            results(&entries, q)
                .into_iter()
                .map(|(choice, _, _)| {
                    let Choice::Tab(id) = choice else {
                        panic!("not a thread")
                    };
                    id
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(""), [4, 8]);
        assert_eq!(ids("layout"), [4, 8]);
        assert_eq!(ids("mobile fix"), [8]);
        assert_eq!(ids("working desk"), [4]);
        assert_eq!(ids("dev: draft"), [8]);
        assert!(ids("mobile working").is_empty());
    }
}
