use super::*;
use crate::{conversation::label, theme::ChromeColors, typography};
use roder_tui::NativeThreadAction;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Focus {
    Name,
    Cancel,
    Confirm,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Subject {
    Thread(sidebar::Bookmark),
    Terminal(usize),
}

pub(super) struct Dialog {
    project: usize,
    subject: Subject,
    delete: bool,
    focus: Focus,
}

impl Dialog {
    pub(super) fn editing(&self) -> bool {
        self.focus == Focus::Name
    }

    fn tab(&mut self, reverse: bool) {
        use Focus::*;
        self.focus = match (self.focus, reverse) {
            (Name, false) | (Confirm, true) => Cancel,
            (Name, true) | (Cancel, false) => Confirm,
            (Cancel, true) if self.delete => Confirm,
            (Confirm, false) if self.delete => Cancel,
            _ => Name,
        };
    }
}

impl Switcher {
    fn for_thread(project: usize, item: sidebar::Bookmark, delete: bool) -> Self {
        let query = if delete {
            String::new()
        } else {
            item.title.clone()
        };
        Self::for_subject(project, Subject::Thread(item), query, delete)
    }

    fn for_subject(project: usize, subject: Subject, query: String, delete: bool) -> Self {
        Self {
            selection: 0..query.len(),
            query,
            page: Page::Thread(Dialog {
                project,
                subject,
                delete,
                focus: if delete { Focus::Cancel } else { Focus::Name },
            }),
            ..Default::default()
        }
    }
}

impl Workspace {
    pub(in crate::workspace) fn rename_active(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .switcher
            .as_ref()
            .is_some_and(|s| matches!(s.page, Page::Thread(_)))
        {
            return;
        }
        let Some(tab) = self.tabs.iter().find(|t| t.id == self.active) else {
            return;
        };
        let dialog = match &tab.content {
            Content::Terminal { title, .. } => Switcher::for_subject(
                tab.project_id,
                Subject::Terminal(tab.id),
                title.name(tab.id),
                false,
            ),
            Content::Chat { .. } => {
                let Some(key) = sidebar::ThreadKey::for_tab(tab) else {
                    return Self::action_error(
                        "Wait for the thread to open before renaming it.",
                        w,
                        cx,
                    );
                };
                Switcher::for_thread(
                    tab.project_id,
                    sidebar::Bookmark {
                        key,
                        title: tab.title(),
                    },
                    false,
                )
            }
        };
        self.open_name_dialog(dialog, w, cx);
    }

    pub(in crate::workspace) fn thread_dialog(
        &mut self,
        project: usize,
        item: sidebar::Bookmark,
        delete: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_name_dialog(Switcher::for_thread(project, item, delete), w, cx);
    }

    fn open_name_dialog(&mut self, dialog: Switcher, w: &mut Window, cx: &mut Context<Self>) {
        self.project_menu = None;
        self.hide_compact_sidebar(w, cx);
        self.prefix = None;
        self.composition = None;
        self.switcher = Some(dialog);
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn confirm_thread_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Switcher {
            page: Page::Thread(dialog),
            query,
            ..
        }) = &self.switcher
        else {
            return;
        };
        if !dialog.delete && query.trim().is_empty() {
            return;
        }
        if let Subject::Terminal(id) = dialog.subject {
            if let Some(tab) = self
                .tabs
                .iter_mut()
                .find(|t| t.id == id && t.project_id == dialog.project)
                && let Content::Terminal { title, .. } = &mut tab.content
            {
                title.custom = Some(query.trim().into());
            }
            self.dismiss_switcher(w, cx);
            return;
        }
        let Subject::Thread(item) = &dialog.subject else {
            return;
        };
        let action = if dialog.delete {
            NativeThreadAction::Delete
        } else {
            NativeThreadAction::Rename(query.trim().into())
        };
        let (project, item) = (dialog.project, item.clone());
        self.dismiss_switcher(w, cx);
        self.thread_operation(project, item, action, w, cx);
    }

    pub(super) fn thread_dialog_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let s = self.switcher.as_mut().unwrap();
        let Page::Thread(dialog) = &mut s.page else {
            return false;
        };
        match k.key.as_str() {
            "escape" => self.dismiss_switcher(w, cx),
            "tab" => dialog.tab(k.modifiers.shift),
            "left" if dialog.delete => dialog.focus = Focus::Cancel,
            "right" if dialog.delete => dialog.focus = Focus::Confirm,
            "enter" | "space" if dialog.focus == Focus::Cancel => self.dismiss_switcher(w, cx),
            "enter" => self.confirm_thread_dialog(w, cx),
            "space" if dialog.focus == Focus::Confirm => self.confirm_thread_dialog(w, cx),
            _ => return !dialog.editing() || s.edit_key(k, cx),
        }
        cx.notify();
        true
    }

    pub(super) fn thread_dialog_view(
        &self,
        s: &Switcher,
        dialog: &Dialog,
        c: ChromeColors,
        cx: &Context<Self>,
    ) -> Div {
        let delete = dialog.delete;
        let terminal = matches!(dialog.subject, Subject::Terminal(_));
        let title = if terminal {
            "Rename terminal"
        } else if delete {
            "Delete thread?"
        } else {
            "Rename thread"
        };
        let mut body = div()
            .id("thread-dialog")
            .role(Role::Dialog)
            .aria_label(title)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .w(px(392.))
            .max_w_full()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .rounded(px(16.))
            .border_1()
            .border_color(c.border)
            .bg(c.panel)
            .shadow_lg()
            .text_color(c.ink)
            .text_size(px(typography::PRIMARY))
            .child(
                label("thread-dialog-title", title.into())
                    .text_size(px(typography::TITLE))
                    .font_weight(FontWeight::SEMIBOLD),
            );
        if delete && let Subject::Thread(item) = &dialog.subject {
            let warning = "This permanently deletes the conversation and its unsent draft. Project files are untouched.";
            body = body
                .child(
                    label("thread-dialog-target", item.title.clone())
                        .truncate()
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(label("thread-dialog-warning", warning.into()).text_color(c.muted));
        } else {
            body = body.child(
                self.switcher_field(
                    s,
                    if terminal {
                        "Terminal name"
                    } else {
                        "Thread name"
                    },
                    dialog.editing(),
                    c,
                    cx,
                )
                .h(px(34.))
                .px_2()
                .rounded_md()
                .border_1()
                .border_color(if dialog.editing() { c.ink } else { c.border })
                .cursor_text()
                .on_click(cx.listener(|app, _, _, cx| {
                    if let Some(Switcher {
                        page: Page::Thread(dialog),
                        ..
                    }) = &mut app.switcher
                    {
                        dialog.focus = Focus::Name;
                        cx.notify();
                    }
                })),
            );
        }
        let button = |label: &'static str, focus: Focus| {
            let confirm = focus == Focus::Confirm;
            let enabled = !confirm || delete || !s.query.trim().is_empty();
            let color = if delete && confirm {
                crate::theme::readable_ink(c.panel, rgb(0xff766b), rgb(0xb42631))
            } else {
                c.ink
            };
            control_base(label, label)
                .flex()
                .items_center()
                .justify_center()
                .h(px(30.))
                .min_w(px(72.))
                .rounded_lg()
                .border_1()
                .border_color(c.border)
                .when(focus == dialog.focus, |d| {
                    d.track_focus(&self.focus).border_color(color)
                })
                .text_color(color)
                .when(confirm, |d| {
                    d.bg(color.opacity(0.1)).font_weight(FontWeight::SEMIBOLD)
                })
                .when(!enabled, |d| d.opacity(0.45).cursor_default())
                .when(enabled, |d| {
                    d.hover(move |d| d.bg(color.opacity(0.17)))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            if confirm {
                                app.confirm_thread_dialog(w, cx);
                            } else {
                                app.dismiss_switcher(w, cx);
                            }
                        }))
                })
        };
        self.switcher_overlay(cx).items_center().child(
            body.child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .child(button("Cancel", Focus::Cancel))
                    .child(button(
                        if delete { "Delete" } else { "Save" },
                        Focus::Confirm,
                    )),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Focus, Page, Subject, Switcher, sidebar};

    fn thread() -> sidebar::Bookmark {
        sidebar::Bookmark {
            key: sidebar::ThreadKey::new("native", "inactive"),
            title: "Résumé 🗂".into(),
        }
    }

    #[test]
    fn rename_selects_the_entire_title_without_editing_the_source() {
        let mut s = Switcher::for_thread(4, thread(), false);
        assert_eq!(s.query[s.selection.clone()], thread().title);
        s.replace(None, "New name");
        assert_eq!(s.query, "New name");
        let Page::Thread(dialog) = s.page else {
            panic!();
        };
        assert_eq!(dialog.subject, Subject::Thread(thread()));
        assert_eq!(dialog.project, 4);
    }

    #[test]
    fn rename_targets_the_original_terminal_with_its_name_selected() {
        let mut s =
            Switcher::for_subject(3, Subject::Terminal(8), "Terminal 8 · zsh".into(), false);
        s.replace(None, "Build");
        assert_eq!(s.query, "Build");
        let Page::Thread(dialog) = s.page else {
            panic!()
        };
        assert_eq!(dialog.subject, Subject::Terminal(8));
        assert_eq!(dialog.project, 3);
        assert!(dialog.editing());
    }

    #[test]
    fn delete_focus_starts_at_cancel_and_cycles_only_between_buttons() {
        let mut s = Switcher::for_thread(4, thread(), true);
        s.replace(None, "ignored");
        assert!(s.query.is_empty());
        let Page::Thread(mut dialog) = s.page else {
            panic!();
        };
        for reverse in [false, true] {
            assert_eq!(dialog.focus, Focus::Cancel);
            dialog.tab(reverse);
            assert_eq!(dialog.focus, Focus::Confirm);
            dialog.tab(reverse);
        }
        assert_eq!(dialog.focus, Focus::Cancel);
    }
}
