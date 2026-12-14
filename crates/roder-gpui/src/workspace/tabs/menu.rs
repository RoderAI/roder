use crate::{theme::ChromeColors, typography, workspace::Workspace};
use gpui::{prelude::*, *};

#[derive(Clone, Copy)]
pub(in crate::workspace) struct Open {
    id: usize,
    anchor: Point<Pixels>,
    selected: Command,
}

impl Open {
    pub(in crate::workspace) fn new(id: usize, anchor: Point<Pixels>) -> Self {
        Self {
            id,
            anchor,
            selected: Command::Bookmark,
        }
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
    fn available(count: usize) -> &'static [Self] {
        if count > 1 {
            &[Self::Bookmark, Self::Left, Self::Right, Self::Close]
        } else {
            &[Self::Bookmark, Self::Close]
        }
    }

    fn caption(self, bookmarked: bool) -> (&'static str, &'static str) {
        match self {
            Self::Bookmark if bookmarked => {
                ("Remove Bookmark", crate::input::shortcut("⌘D", "Ctrl+D"))
            }
            Self::Bookmark => ("Bookmark", crate::input::shortcut("⌘D", "Ctrl+D")),
            Self::Left => ("Move Tab Left", crate::input::shortcut("⌥⌘[", "Alt+Ctrl+[")),
            Self::Right => (
                "Move Tab Right",
                crate::input::shortcut("⌥⌘]", "Alt+Ctrl+]"),
            ),
            Self::Close => ("Close Tab", crate::input::shortcut("⇧⌘W", "Shift+Ctrl+W")),
        }
    }

    fn next(self, items: &[Self], reverse: bool) -> Self {
        let index = items.iter().position(|&item| item == self).unwrap_or(0);
        let step = if reverse { items.len() - 1 } else { 1 };
        items[(index + step) % items.len()]
    }
}

impl Workspace {
    pub(in crate::workspace) fn project_menu_overlay<T: ParentElement + InteractiveElement>(
        &self,
        root: T,
        colors: ChromeColors,
        cx: &Context<Self>,
    ) -> T {
        let Some(open) = self.project_menu else {
            return root;
        };
        let Some(project) = self.projects.iter().find(|p| p.id == open.id) else {
            return root;
        };
        let items = Command::available(self.projects.len());
        let mut popup = div()
            .id(("project-menu", open.id))
            .role(Role::Menu)
            .aria_label("Project tab actions")
            .occlude()
            .flex()
            .flex_col()
            .w(px(196.))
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
                // A second right-click can open another tab's menu directly.
                if event.button != MouseButton::Right {
                    cx.stop_propagation();
                }
            }));
        for &command in items {
            if matches!(command, Command::Left | Command::Close) {
                popup = popup.child(
                    div()
                        .h(px(1.))
                        .mx_2()
                        .my(px(4.))
                        .bg(colors.ink.opacity(0.13)),
                );
            }
            let (label, shortcut) = command.caption(project.bookmarked);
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
                    .when(open.selected == command, |d| {
                        d.aria_active_descendant()
                            .bg(colors.ink.opacity(0.10))
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .on_hover(cx.listener(move |app, hovered: &bool, _, cx| {
                        if *hovered {
                            app.select_project_action(open.id, command, cx);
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
                        app.run_project_action(open.id, command, w, cx);
                        cx.stop_propagation();
                    })),
            );
        }
        let menu = anchored()
            .position(open.anchor)
            .anchor(Anchor::TopLeft)
            .snap_to_window_with_margin(px(8.))
            .child(crate::motion::fade_in(popup, "project-menu-enter"));
        root.child(deferred(menu)).capture_key_down(cx.listener(
            move |app, event: &KeyDownEvent, w, cx| {
                let m = event.keystroke.modifiers;
                let key = event.keystroke.key.as_str();
                if app.project_menu.is_none() {
                    return;
                }
                if m.secondary(cx) && (matches!(key, "q" | "o" | "k") || (m.shift && key == "f")) {
                    app.project_menu = None;
                    cx.notify();
                    return;
                }
                match key {
                    "up" | "down" | "tab" => {
                        let reverse = key == "up" || (key == "tab" && m.shift);
                        app.select_project_action(open.id, open.selected.next(items, reverse), cx);
                    }
                    "enter" | "space" => app.run_project_action(open.id, open.selected, w, cx),
                    // The menu may belong to a background project. Keep its shortcuts local.
                    "d" if m.secondary(cx) => {
                        app.run_project_action(open.id, Command::Bookmark, w, cx)
                    }
                    "w" if m.secondary(cx) && m.shift => {
                        app.run_project_action(open.id, Command::Close, w, cx)
                    }
                    "[" if m.secondary(cx) && m.alt => {
                        app.run_project_action(open.id, Command::Left, w, cx)
                    }
                    "]" if m.secondary(cx) && m.alt => {
                        app.run_project_action(open.id, Command::Right, w, cx)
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
            },
        ))
    }

    fn select_project_action(&mut self, id: usize, command: Command, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.project_menu
            && open.id == id
            && open.selected != command
        {
            open.selected = command;
            cx.notify();
        }
    }

    fn run_project_action(
        &mut self,
        id: usize,
        command: Command,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.project_menu.is_none_or(|menu| menu.id != id) {
            return;
        }
        self.project_menu = None;
        cx.notify();
        match command {
            Command::Bookmark => self.toggle_bookmark(id, cx),
            Command::Close => self.close_project(id, w, cx),
            Command::Left => self.move_project_by(id, -1, cx),
            Command::Right => self.move_project_by(id, 1, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Command;

    #[test]
    fn tab_menu_cycles_over_available_actions() {
        let single = Command::available(1);
        assert_eq!(Command::Bookmark.next(single, false), Command::Close);
        assert_eq!(Command::Close.next(single, false), Command::Bookmark);
        let multiple = Command::available(3);
        assert_eq!(Command::Bookmark.next(multiple, true), Command::Close);
        assert_eq!(Command::Close.next(multiple, true), Command::Right);
        assert_eq!(Command::Bookmark.next(multiple, false), Command::Left);
    }
}
