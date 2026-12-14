use super::*;

pub(in crate::workspace) enum BookmarkJump {
    Previous,
    Next,
    Index(usize),
}

impl BookmarkJump {
    fn target(self, count: usize, current: Option<usize>) -> Option<usize> {
        if count == 0 {
            return None;
        }
        match self {
            Self::Previous => Some(current.unwrap_or(0).checked_sub(1).unwrap_or(count - 1)),
            Self::Next => Some(current.map_or(0, |i| (i + 1) % count)),
            Self::Index(i) => (i < count).then_some(i),
        }
    }
}

impl Workspace {
    pub(in crate::workspace) fn jump_bookmark(
        &mut self,
        jump: BookmarkJump,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.projects.iter().find(|p| p.selected == self.active) else {
            return;
        };
        let bookmarks = &self.thread_layouts.get(&p.target).bookmarks;
        let current = self
            .tabs
            .iter()
            .find(|t| t.id == self.active)
            .and_then(ThreadKey::for_tab)
            .and_then(|key| bookmarks.iter().position(|b| b.key == key));
        if let Some(index) = jump.target(bookmarks.len(), current) {
            self.open_history_thread(p.id, &bookmarks[index].thread(), w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::BookmarkJump::*;

    #[test]
    fn bookmark_shortcuts_wrap_and_skip_missing_slots() {
        assert_eq!(Next.target(0, None), None);
        assert_eq!(Next.target(3, None), Some(0));
        assert_eq!(Previous.target(3, None), Some(2));
        assert_eq!(Next.target(3, Some(2)), Some(0));
        assert_eq!(Previous.target(3, Some(0)), Some(2));
        assert_eq!(Index(1).target(2, None), Some(1));
        assert_eq!(Index(2).target(2, None), None);
    }
}
