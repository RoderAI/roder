use super::Terminal;
use alacritty_terminal::{
    grid::Dimensions,
    index::{Boundary, Column, Direction, Line, Point, Side},
    selection::{Selection, SelectionType},
    term::search::RegexSearch,
};
use gpui::{Div, div, prelude::*, px, rgb};

impl Terminal {
    pub(super) fn search(&self, step: Option<Direction>) {
        let mut term = self.session.term.lock();
        let last = term.selection.take().and_then(|s| s.to_range(&term));
        let Some(query) = self.find.as_ref().filter(|s| !s.is_empty()) else {
            return;
        };
        let Ok(mut re) = RegexSearch::new(&regex::escape(query)) else {
            return;
        };
        let origin = match (step, last) {
            (Some(Direction::Right), Some(range)) => range.end.add(&*term, Boundary::None, 1),
            (Some(Direction::Left), Some(range)) => range.start.sub(&*term, Boundary::None, 1),
            _ => Point::new(Line(-(term.grid().display_offset() as i32)), Column(0)),
        };
        let dir = step.unwrap_or(Direction::Right);
        if let Some(hit) = term.search_next(&mut re, origin, dir, Side::Left, None) {
            let mut selection = Selection::new(SelectionType::Simple, *hit.start(), Side::Left);
            selection.update(*hit.end(), Side::Right);
            term.scroll_to_point(*hit.start());
            term.selection = Some(selection);
        }
    }

    pub(super) fn select_all(&self) {
        let mut term = self.session.term.lock();
        let mut selection = Selection::new(
            SelectionType::Simple,
            Point::new(term.topmost_line(), Column(0)),
            Side::Left,
        );
        selection.update(
            Point::new(term.bottommost_line(), term.last_column()),
            Side::Right,
        );
        term.selection = Some(selection);
    }

    pub(super) fn insert_text(&mut self, text: &str) {
        if let Some(query) = &mut self.find {
            query.extend(
                text.chars()
                    .filter(|c| !c.is_control())
                    .take(512usize.saturating_sub(query.chars().count())),
            );
            self.search(None);
        } else {
            self.session.input(text);
        }
    }

    pub(super) fn find_bar(&self, query: &str) -> Div {
        let missing = !query.is_empty() && self.session.term.lock().selection.is_none();
        div()
            .absolute()
            .top_1()
            .right_2()
            .max_w_full()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(rgb(0x303033))
            .text_color(rgb(0xefeeeb))
            .text_size(px(13.))
            .flex()
            .gap_2()
            .items_center()
            .child(div().text_color(rgb(0xbababb)).child("Find"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(format!("{query}{}│", self.marked)),
            )
            .child(div().text_color(rgb(0xbababb)).child(if missing {
                "No match · Esc"
            } else {
                "⇧↵  ↵  Esc"
            }))
    }
}
