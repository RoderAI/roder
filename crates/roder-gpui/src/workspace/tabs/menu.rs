mod commands;
mod dispatch;
mod palette;
use crate::{icons::Icon, session::Target, theme::readable_ink};
use commands::Command;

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
    page: Option<Command>,
    destinations: Vec<Target>,
    scroll: ScrollHandle,
}

impl Open {
    pub(in crate::workspace) fn new(id: usize, anchor: Point<Pixels>) -> Self {
        Self {
            id,
            thread: None,
            anchor,
            selected: Selection::Action(Command::Bookmark),
            page: None,
            destinations: vec![],
            scroll: Default::default(),
        }
    }

    pub(in crate::workspace) fn is_thread(&self) -> bool {
        self.thread.is_some()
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
        let mut open = Open {
            thread: Some(bookmark),
            ..Open::new(project, position)
        };
        if let Some(p) = self.projects.iter().find(|p| p.id == project) {
            open.selected = Selection::Action(open.actions(p, self.projects.len())[0]);
        }
        self.project_menu = Some(open);
        cx.notify();
    }

    pub(in crate::workspace) fn project_menu_overlay<T: ParentElement + InteractiveElement>(
        &self,
        root: T,
        colors: ChromeColors,
        window: &Window,
        cx: &Context<Self>,
    ) -> T {
        let Some(open) = &self.project_menu else {
            return root;
        };
        let Some(project) = self.projects.iter().find(|p| p.id == open.id) else {
            return root;
        };
        let thread = open.is_thread();
        let items = open.actions(project, self.projects.len());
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
            .w(px(if thread { 246. } else { 234. }))
            .max_h(window.viewport_size().height - px(16.))
            .overflow_y_scroll()
            .track_scroll(&open.scroll)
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
        for (i, &command) in items.iter().enumerate() {
            let (label, icon, shortcut) = command.details(open, project, bookmarked);
            let checked = matches!(command, Command::Tag(Some(tag)) if open.thread.as_ref()
                .is_some_and(|t| self.labels.work(&project.target, &t.key).contains(&tag)));
            let choice = Selection::Action(command);
            let ink = if command == Command::Delete {
                readable_ink(colors.panel, rgb(0xff7873), rgb(0xbe2926))
            } else {
                colors.ink
            };
            let row = div()
                .id(("project-action", i))
                .role(Role::MenuItem)
                .aria_label(if checked {
                    format!("{label}, selected")
                } else {
                    label.clone()
                })
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(28.))
                .px(px(9.))
                .rounded(px(7.))
                .text_size(px(typography::PRIMARY))
                .text_color(ink)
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
                .when_some(icon, |d, icon| d.child(icon.draw(ink).size(px(15.))))
                .child(div().min_w_0().flex_1().truncate().child(label))
                .when(checked, |d| d.child(Icon::Check.draw(ink).size(px(15.))))
                .when(command.submenu(), |d| {
                    d.child(Icon::ChevronRight.draw(colors.muted).size(px(14.)))
                })
                .when(!shortcut.is_empty(), |d| {
                    d.child(
                        div()
                            .text_color(colors.muted)
                            .text_size(px(typography::UI))
                            .child(shortcut),
                    )
                })
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.run_action(choice, w, cx);
                    cx.stop_propagation();
                }));
            popup = popup.child(
                div()
                    .flex_none()
                    .when(command.divider(), |d| d.child(divider(colors)))
                    .child(row),
            );
        }
        if open.page.is_none() {
            popup = popup.child(
                div()
                    .flex_none()
                    .child(divider(colors))
                    .child(palette::palette(open.selected, current, colors, cx)),
            );
        }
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
                if m.secondary(cx) && (matches!(key, "q" | "o" | "k") || (m.shift && key == "f")) {
                    app.project_menu = None;
                    cx.notify();
                    return;
                }
                let sub = menu.page.is_some();
                let action = match key {
                    "up" | "down" | "tab" => {
                        let reverse = key == "up" || (key == "tab" && m.shift);
                        let next = if sub {
                            let at = items
                                .iter()
                                .position(|a| Selection::Action(*a) == selected)
                                .unwrap_or(0);
                            let step = if reverse { items.len() - 1 } else { 1 };
                            Selection::Action(items[(at + step) % items.len()])
                        } else {
                            selected.next(&items, current, reverse)
                        };
                        let index = items
                            .iter()
                            .position(|a| Selection::Action(*a) == next)
                            .unwrap_or(items.len());
                        menu.scroll.scroll_to_item(index);
                        app.select_action(next, cx);
                        None
                    }
                    "escape" | "left" if sub => Some(Selection::Action(Command::Back)),
                    "right" if matches!(selected, Selection::Action(a) if a.submenu()) => {
                        Some(selected)
                    }
                    "left" | "right" if !sub => {
                        menu.scroll.scroll_to_item(items.len());
                        app.select_action(selected.horizontal(key == "left"), cx);
                        None
                    }
                    "enter" | "space" => Some(selected),
                    "escape" => {
                        app.project_menu = None;
                        cx.notify();
                        None
                    }
                    _ => Command::shortcut(key, m, thread)
                        .filter(|action| items.contains(action))
                        .map(Selection::Action),
                };
                if let Some(choice) = action {
                    app.run_action(choice, w, cx);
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
            let first = Action(actions[0]);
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
    fn split_actions_are_adjacent_and_only_available_on_threads() {
        use crate::workspace::panes::Split;
        let actions = Command::available(1, true);
        let right = SplitPane(Split::Right);
        let down = SplitPane(Split::Down);
        assert!(actions.contains(&right));
        assert_eq!(Action(right).next(actions, None, false), Action(down));
        assert!(
            !Command::available(2, false)
                .iter()
                .any(|c| matches!(c, SplitPane(_)))
        );
    }

    #[test]
    fn thread_menu_keeps_tab_actions_out_and_labels_reachable() {
        let actions = Command::available(3, true);
        assert!(!actions.contains(&Close));
        assert!(actions.contains(&Work));
        assert!(Work.submenu());
        assert!(!Command::available(3, false).contains(&Work));
        assert_eq!(Action(Rename).next(actions, None, false), Action(Bookmark));
        let red = Action(OpenIn).next(actions, None, false);
        assert_eq!(red.horizontal(false), Color(Some(Label::Orange)));
        assert_eq!(red.horizontal(true), Color(None));
        assert_eq!(Color(None).horizontal(false), red);
        assert_eq!(red.next(actions, None, false), Action(Rename));
    }
}
