mod palette;

use crate::{
    theme::ChromeColors,
    typography,
    workspace::{Workspace, labels::Label, sidebar::Bookmark},
};
use gpui::{prelude::*, *};

pub(in crate::workspace) struct Open {
    id: usize,
    thread: Option<Bookmark>,
    anchor: Point<Pixels>,
    selected: Selection,
}

impl Open {
    pub(in crate::workspace) fn new(id: usize, anchor: Point<Pixels>) -> Self {
        Self {
            id,
            thread: None,
            anchor,
            selected: Selection::Action(Command::Bookmark),
        }
    }

    pub(in crate::workspace) fn is_thread(&self) -> bool {
        self.thread.is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Bookmark,
    Left,
    Right,
    Close,
}

impl Command {
    fn available(count: usize, thread: bool) -> &'static [Self] {
        if thread {
            &[Self::Bookmark]
        } else if count > 1 {
            &[Self::Bookmark, Self::Left, Self::Right, Self::Close]
        } else {
            &[Self::Bookmark, Self::Close]
        }
    }

    fn caption(self, bookmarked: bool, thread: bool) -> (&'static str, &'static str) {
        match self {
            Self::Bookmark => (
                if bookmarked {
                    "Remove Bookmark"
                } else {
                    "Bookmark"
                },
                if thread { "⇧⌘D" } else { "⌘D" },
            ),
            Self::Left => ("Move Tab Left", "⌥⌘["),
            Self::Right => ("Move Tab Right", "⌥⌘]"),
            Self::Close => ("Close Tab", "⇧⌘W"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Selection {
    Action(Command),
    Color(Option<Label>),
}

impl Selection {
    fn swatches() -> impl Iterator<Item = Option<Label>> {
        Label::ALL.into_iter().map(Some).chain([None])
    }

    // The palette is a single row for vertical navigation. Left/right navigate
    // within it, including the explicit clear control at the end.
    fn next(self, actions: &[Command], current: Option<Label>, reverse: bool) -> Self {
        let index = match self {
            Self::Action(action) => actions.iter().position(|a| *a == action).unwrap_or(0),
            Self::Color(_) => actions.len(),
        };
        let step = if reverse { actions.len() } else { 1 };
        let next = (index + step) % (actions.len() + 1);
        actions.get(next).map_or_else(
            || Self::Color(current.or(Some(Label::ALL[0]))),
            |&command| Self::Action(command),
        )
    }

    fn horizontal(self, reverse: bool) -> Self {
        let count = Label::ALL.len() + 1;
        let index = match Self::swatches().position(|color| Self::Color(color) == self) {
            Some(index) if reverse => (index + count - 1) % count,
            Some(index) => (index + 1) % count,
            None if reverse => count - 1,
            None => 0,
        };
        Self::Color(Label::ALL.get(index).copied())
    }
}

fn divider(colors: ChromeColors) -> Div {
    div()
        .h(px(1.))
        .mx_2()
        .my(px(4.))
        .bg(colors.ink.opacity(0.13))
}

impl Workspace {
    pub(in crate::workspace) fn open_thread_menu(
        &mut self,
        project: usize,
        bookmark: Bookmark,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.prefix = None;
        self.project_menu = Some(Open {
            thread: Some(bookmark),
            ..Open::new(project, position)
        });
        cx.notify();
    }

    pub(in crate::workspace) fn project_menu_overlay<T: ParentElement + InteractiveElement>(
        &self,
        root: T,
        colors: ChromeColors,
        cx: &Context<Self>,
    ) -> T {
        let Some(open) = &self.project_menu else {
            return root;
        };
        let Some(project) = self.projects.iter().find(|p| p.id == open.id) else {
            return root;
        };
        let thread = open.is_thread();
        let items = Command::available(self.projects.len(), thread);
        let bookmarked = open.thread.as_ref().map_or(project.bookmarked, |b| {
            self.thread_bookmarked(project.id, &b.key)
        });
        let current = self.color_for(open.id, open.thread.as_ref().map(|b| &b.key));
        let mut popup = div()
            .id(("project-menu", open.id))
            .role(Role::Menu)
            .aria_label(if thread {
                "Thread actions"
            } else {
                "Project tab actions"
            })
            .occlude()
            .flex()
            .flex_col()
            .w(px(234.))
            .p(px(5.))
            .rounded(px(12.))
            .bg(colors.panel.blend(colors.ink.opacity(0.045)))
            .border_1()
            .border_color(colors.border.blend(colors.ink.opacity(0.10)))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .on_mouse_down_out(cx.listener(|app, event: &MouseDownEvent, w, cx| {
                app.project_menu = None;
                cx.notify();
                w.prevent_default();
                // A second right-click can open another menu directly.
                if event.button != MouseButton::Right {
                    cx.stop_propagation();
                }
            }));
        for &command in items {
            if matches!(command, Command::Left | Command::Close) {
                popup = popup.child(divider(colors));
            }
            let (label, shortcut) = command.caption(bookmarked, thread);
            let choice = Selection::Action(command);
            popup = popup.child(
                div()
                    .id(("project-action", command as usize))
                    .role(Role::MenuItem)
                    .aria_label(label)
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(28.))
                    .px(px(9.))
                    .rounded(px(7.))
                    .text_size(px(typography::PRIMARY))
                    .text_color(colors.ink)
                    .when(open.selected == choice, |d| {
                        d.aria_active_descendant()
                            .bg(colors.ink.opacity(0.10))
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .on_hover(cx.listener(move |app, hovered: &bool, _, cx| {
                        if *hovered {
                            app.select_action(choice, cx);
                        }
                    }))
                    .child(label)
                    .child(
                        div()
                            .text_color(colors.muted)
                            .text_size(px(typography::UI))
                            .child(shortcut),
                    )
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.run_action(choice, w, cx);
                        cx.stop_propagation();
                    })),
            );
        }
        let popup = popup.child(divider(colors)).child(palette::palette(
            open.selected,
            current,
            colors,
            cx,
        ));
        let menu = anchored()
            .position(open.anchor)
            .anchor(Anchor::TopLeft)
            .snap_to_window_with_margin(px(8.))
            .child(crate::motion::fade_in(popup, "project-menu-enter"));
        root.child(deferred(menu).with_priority(2))
            .capture_key_down(cx.listener(move |app, event: &KeyDownEvent, w, cx| {
                let m = event.keystroke.modifiers;
                let key = event.keystroke.key.as_str();
                let Some(menu) = &app.project_menu else {
                    return;
                };
                let selected = menu.selected;
                if m.platform && (matches!(key, "q" | "o" | "k") || (m.shift && key == "f")) {
                    app.project_menu = None;
                    cx.notify();
                    return;
                }
                match key {
                    "up" | "down" | "tab" => {
                        let reverse = key == "up" || (key == "tab" && m.shift);
                        app.select_action(selected.next(items, current, reverse), cx);
                    }
                    "left" | "right" => app.select_action(selected.horizontal(key == "left"), cx),
                    "enter" | "space" => app.run_action(selected, w, cx),
                    // Keep shortcuts local to the right-clicked background project or thread.
                    "d" if m.platform && m.shift == thread => {
                        app.run_action(Selection::Action(Command::Bookmark), w, cx)
                    }
                    "w" if m.platform && m.shift && !thread => {
                        app.run_action(Selection::Action(Command::Close), w, cx)
                    }
                    "[" if m.platform && m.alt && !thread => {
                        app.run_action(Selection::Action(Command::Left), w, cx)
                    }
                    "]" if m.platform && m.alt && !thread => {
                        app.run_action(Selection::Action(Command::Right), w, cx)
                    }
                    "escape" => {
                        app.project_menu = None;
                        cx.notify();
                    }
                    // Never forward a menu keystroke to a different project's composer.
                    _ => {}
                }
                w.prevent_default();
                cx.stop_propagation();
            }))
    }

    fn select_action(&mut self, choice: Selection, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.project_menu
            && open.selected != choice
        {
            open.selected = choice;
            cx.notify();
        }
    }

    fn run_action(&mut self, choice: Selection, w: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.project_menu.take() else {
            return;
        };
        let id = open.id;
        cx.notify();
        match choice {
            Selection::Color(color) => {
                let key = open.thread.as_ref().map(|b| &b.key);
                let current = self.color_for(id, key);
                let next = color.filter(|&label| Some(label) != current);
                if let Err(err) = self.set_color(id, key, next) {
                    drop(w.prompt(
                        PromptLevel::Warning,
                        "Could not save color label",
                        Some(&err.to_string()),
                        &[PromptButton::ok("OK")],
                        cx,
                    ));
                }
            }
            Selection::Action(Command::Bookmark) => match open.thread {
                Some(thread) => self.toggle_thread_bookmark(id, thread, cx),
                None => self.toggle_bookmark(id, cx),
            },
            Selection::Action(Command::Close) => self.close_project(id, w, cx),
            Selection::Action(Command::Left) => self.move_project_by(id, -1, cx),
            Selection::Action(Command::Right) => self.move_project_by(id, 1, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Command::{self, *},
        Label,
        Selection::*,
    };

    #[test]
    fn tab_menu_cycles_over_available_actions_and_palette() {
        let single = Command::available(1, false);
        assert_eq!(Action(Bookmark).next(single, None, false), Action(Close));
        assert_eq!(
            Action(Close).next(single, None, false),
            Color(Some(Label::Red))
        );
        let multiple = Command::available(3, false);
        assert_eq!(
            Action(Bookmark).next(multiple, Some(Label::Blue), true),
            Color(Some(Label::Blue))
        );
        assert_eq!(Action(Close).next(multiple, None, true), Action(Right));
        assert_eq!(Action(Bookmark).next(multiple, None, false), Action(Left));
    }

    #[test]
    fn keyboard_reaches_every_label_then_clear_in_both_menus() {
        for thread in [false, true] {
            let actions = Command::available(2, thread);
            let first = Action(Bookmark);
            let mut cursor = first.next(actions, None, true);
            for color in Label::ALL {
                assert_eq!(cursor, Color(Some(color)));
                cursor = cursor.horizontal(false);
            }
            assert_eq!(cursor, Color(None));
            assert_eq!(cursor.next(actions, None, false), first);
            for color in Label::ALL.into_iter().rev() {
                cursor = cursor.horizontal(true);
                assert_eq!(cursor, Color(Some(color)));
            }
        }
    }

    #[test]
    fn thread_menu_only_offers_bookmark_and_labels() {
        let actions = Command::available(3, true);
        assert_eq!(actions, &[Bookmark]);
        let red = Action(Bookmark).next(actions, None, false);
        assert_eq!(red.horizontal(false), Color(Some(Label::Orange)));
        assert_eq!(red.horizontal(true), Color(None));
        assert_eq!(Color(None).horizontal(false), red);
        assert_eq!(red.next(actions, None, false), Action(Bookmark));
    }
}
