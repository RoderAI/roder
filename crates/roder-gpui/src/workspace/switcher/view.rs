use super::*;
use crate::typography;

const QUERY: f32 = 44.;
const ROW: f32 = 36.;
const INSET: f32 = 8.;
const GAP: f32 = 5.;

impl Workspace {
    pub(in crate::workspace) fn switcher_view(
        &self,
        c: crate::theme::ChromeColors,
        cx: &Context<Self>,
    ) -> Div {
        let s = self.switcher.as_ref().unwrap();
        let mut list = div()
            .id("switch-results")
            .overflow_y_scroll()
            .track_scroll(&s.scroll)
            .mt(px(GAP))
            .min_h_0();
        let choices = self.choices(cx);
        let height = 2. * (INSET + 1.) + QUERY + GAP + ROW * choices.len().clamp(1, 8) as f32;
        let placeholder = match s.page {
            Page::Sandboxes => "Sandboxes · Search providers",
            Page::Boat(_) => "Sandboxes › Boat · Search machines and actions",
            Page::SshProgress(..) => "Sandboxes › SSH · Project setup",
            Page::SetupSsh => "Clone current GitHub project · SSH alias or user@host",
            Page::Ssh => "SSH alias or ssh://user@host/path",
            Page::Bookmarks => "Search bookmarked projects",
            Page::Themes(_) => "Search themes",
            Page::All => "Search projects, threads, commands, SSH hosts or paste a folder path",
        };
        if choices.is_empty() {
            list = list.child(div().px_3().py_2().text_color(c.muted).child(
                if matches!(s.page, Page::Bookmarks) && self.bookmarks.is_empty() {
                    "Use ⌘D to bookmark the current project."
                } else {
                    "No matches"
                },
            ));
        }
        for (i, (choice, title, host)) in choices.into_iter().enumerate() {
            use crate::icons::{Icon, button};
            let current = match &choice {
                Choice::Theme(theme) => theme.current,
                Choice::Tab(id) => *id == self.active,
                Choice::Project(t) => self
                    .projects
                    .iter()
                    .any(|p| p.target == *t && p.id == self.active_project_id()),
                _ => false,
            };
            let icon = match &choice {
                #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
                Choice::Update { .. } => Icon::Refresh,
                Choice::Theme(_) if current => Icon::Check,
                Choice::Themes | Choice::Theme(_) => Icon::Theme,
                Choice::Project(t) if self.bookmarks.contains(t) => Icon::Bookmark,
                Choice::Tab(_) | Choice::History(_, _) | Choice::Draft(..) | Choice::Browse => {
                    Icon::Threads
                }
                Choice::Bookmarks => Icon::Bookmarks,
                Choice::Commands => Icon::Commands,
                Choice::Sandboxes | Choice::Boat(boat::Action::List) => Icon::Sandbox,
                Choice::Status
                | Choice::CloneSsh(_)
                | Choice::Boat(_)
                | Choice::SetupSsh
                | Choice::Connect
                | Choice::Ssh(_) => Icon::Terminal,
                _ => Icon::Folder,
            };
            let remove = match &choice {
                Choice::Project(t) if matches!(s.page, Page::Bookmarks) => Some(t.clone()),
                _ => None,
            };
            let enabled = choice.enabled();
            list = list.child(
                div()
                    .id(("switch", i))
                    .role(Role::Button)
                    .aria_label(title.clone())
                    .when(!host.is_empty(), |d| d.aria_description(host.clone()))
                    .px_3()
                    .h(px(ROW))
                    .flex_none()
                    .border_1()
                    .border_color(transparent_black())
                    .gap_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded_md()
                    .when(i == s.selected, |d| {
                        d.border_color(c.muted).bg(c.ink.opacity(0.06))
                    })
                    .when(current, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(enabled, |d| {
                        d.cursor_pointer().hover(|d| d.bg(c.ink.opacity(0.09)))
                    })
                    .when(!enabled, |d| d.opacity(0.6))
                    .child(icon.draw(if current { c.ink } else { c.muted }))
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .map(|row| {
                        if let Choice::Theme(theme) = &choice {
                            row.child(theme.swatches(c.border))
                        } else {
                            row.child(
                                div()
                                    .max_w(relative(0.4))
                                    .truncate()
                                    .text_size(px(typography::SMALL))
                                    .text_color(c.muted)
                                    .child(host),
                            )
                        }
                    })
                    .when_some(remove, |row, t| {
                        row.child(
                            button(
                                ("remove-bookmark", i),
                                Icon::Close,
                                "Remove bookmark",
                                "Remove bookmark",
                                c,
                            )
                            .on_click(cx.listener(
                                move |app, _, _, cx| {
                                    cx.stop_propagation();
                                    app.set_bookmark(t.clone(), false, cx);
                                    let count = app.choices(cx).len();
                                    if let Some(s) = &mut app.switcher {
                                        s.selected = s.selected.min(count.saturating_sub(1));
                                    }
                                },
                            )),
                        )
                    })
                    .when(enabled, |d| {
                        d.on_click(
                            cx.listener(move |app, _, w, cx| app.choose(choice.clone(), w, cx)),
                        )
                    }),
            );
        }
        let (text, selection, _) = self.document();
        // Keep the insertion point visible while editing a long folder path.
        s.input_scroll
            .scroll_to_item(1 + usize::from(!selection.is_empty()));
        let field = div()
            .id("switch-input")
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&s.input_scroll)
            .whitespace_nowrap()
            .flex()
            .items_center()
            .child(div().flex_none().child(text[..selection.start].to_owned()))
            .when(!selection.is_empty(), |d| {
                d.child(
                    div()
                        .flex_none()
                        .bg(c.selected)
                        .child(text[selection.clone()].to_owned()),
                )
            })
            .child(
                div()
                    .flex_none()
                    .w(px(1.))
                    .h(px(17.))
                    .bg(c.ink)
                    .child(self.text_input_handler(cx).size_full()),
            )
            .child(div().flex_none().child(text[selection.end..].to_owned()))
            .when(text.is_empty(), |d| {
                d.child(div().text_color(c.muted).child(placeholder))
            });
        div()
            .absolute()
            .inset_0()
            .pt_8()
            .px_4()
            .pb_4()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("dismiss-switcher")
                    .absolute()
                    .inset_0()
                    .bg(black().opacity(0.24))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                    .on_click(cx.listener(|app, _, w, cx| {
                        cx.stop_propagation();
                        app.dismiss_switcher(w, cx);
                    })),
            )
            .child(
                div()
                    .id("switcher-dialog")
                    .role(Role::Dialog)
                    .aria_label(placeholder)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                    .w(px(540.))
                    .max_w_full()
                    .h(px(height))
                    .max_h_full()
                    .p(px(INSET))
                    .flex()
                    .flex_col()
                    .rounded(px(16.))
                    .border_1()
                    .border_color(c.border)
                    .bg(c.panel)
                    .shadow_lg()
                    .child(
                        div()
                            .id("switch-query")
                            .flex_none()
                            .overflow_hidden()
                            .role(Role::TextInput)
                            .track_focus(&self.focus)
                            .aria_label(if matches!(s.page, Page::Ssh) {
                                "SSH destination"
                            } else {
                                placeholder
                            })
                            .aria_value(text.clone())
                            .h(px(QUERY))
                            .px_3()
                            .flex()
                            .items_center()
                            .gap_2()
                            .border_b_1()
                            .border_color(c.border)
                            .child(crate::icons::Icon::Search.draw(c.muted))
                            .child(field),
                    )
                    .child(list),
            )
    }
}
