use super::*;
use crate::theme::{ChromeColors, luminance, readable_ink};
use crate::titlebar::{group_stops, vertical};
use crate::typography;

const QUERY: f32 = 44.;
const ROW: f32 = 36.;
const INSET: f32 = 8.;
const GAP: f32 = 5.;

// Composite the toolbar finish over the panel instead of the transcript.
fn frost(c: ChromeColors) -> (ChromeColors, Rgba) {
    let top = c.panel.blend(group_stops(c.panel)[0]);
    let edge = if luminance(c.panel) > 0.179 {
        c.panel
    } else {
        top
    };
    let hover = edge.blend(c.ink.opacity(0.09));
    (
        ChromeColors {
            panel: top,
            ink: readable_ink(hover, c.ink, c.ink),
            muted: readable_ink(hover, c.muted, c.muted),
            ..c
        },
        c.panel,
    )
}

impl Workspace {
    pub(in crate::workspace) fn canvas_edit(
        &mut self,
        id: usize,
        edit: project_home::Edit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = edit.text().to_owned();
        self.composition = None;
        self.switcher = Some(Switcher {
            selection: 0..query.len(),
            query,
            page: Page::Canvas(id, edit),
            ..Default::default()
        });
        w.focus(&self.focus, cx);
        cx.notify();
    }

    pub(in crate::workspace) fn switcher_view(
        &self,
        c: crate::theme::ChromeColors,
        cx: &Context<Self>,
    ) -> Div {
        let s = self.switcher.as_ref().unwrap();
        let placeholder = match &s.page {
            Page::Chrome(dialog) => return self.chrome_view(dialog, c, cx),
            #[cfg(target_os = "macos")]
            Page::ComputerUse(dialog) => return self.computer_use_view(dialog, c, cx),
            Page::Mobile(dialog) => return self.mobile_view(dialog, c, cx),
            Page::Git(screen) if !screen.searchable() => return self.git_dialog(screen, c, cx),
            Page::Git(_) => "Switch Branch · Search local branches",
            Page::Goal(dialog) => return self.goal_view(s, dialog, c, cx),
            Page::Canvas(_, edit) => {
                let title = if matches!(edit, project_home::Edit::Issue(_)) {
                    "Issue title"
                } else {
                    "Canvas block"
                };
                return div()
                    .w(px(470.))
                    .max_w_full()
                    .bg(c.panel)
                    .rounded_xl()
                    .shadow_lg()
                    .p_3()
                    .text_color(c.ink)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .occlude()
                    .child(title)
                    .child(
                        self.switcher_field(s, title, true, c, cx)
                            .h(px(36.))
                            .border_1()
                            .border_color(c.border)
                            .rounded_md()
                            .px_2(),
                    )
                    .child(
                        div()
                            .text_size(px(typography::UI))
                            .text_color(c.muted)
                            .child("Enter to save · Esc to cancel"),
                    );
            }
            Page::Thread(dialog) => return self.thread_dialog_view(s, dialog, c, cx),
            Page::Sandboxes => "Sandboxes · Search providers",
            Page::Boat(_) => "Sandboxes › Boat · Search machines and actions",
            Page::Compute(compute::Screen::Keys(..)) => {
                "ComputeSDK › API key · Copy your key, then choose an action"
            }
            Page::Compute(_) => "Sandboxes › ComputeSDK · Search sandboxes and actions",
            Page::SshProgress(..) => "Sandboxes › Project setup",
            Page::SetupSsh => "Clone current GitHub project · SSH alias or user@host",
            Page::Ssh => "SSH alias or ssh://user@host/path",
            Page::Bookmarks => "Search bookmarked projects",
            Page::Active(_) => "Switch open threads · Search by thread, project or status",
            Page::Themes(_) => "Search themes",
            Page::All => "Search projects, threads, commands, SSH hosts or paste a folder path",
        };
        let bookmarks = matches!(s.page, Page::Bookmarks);
        let selected = bookmarks.then(|| tabs::Surface::new(c, None));
        let (c, end) = if bookmarks { frost(c) } else { (c, c.panel) };
        let row_height = if bookmarks { 42. } else { ROW };
        let mut list = div()
            .id("switch-results")
            .overflow_y_scroll()
            .track_scroll(&s.scroll)
            .mt(px(GAP))
            .min_h_0();
        let choices = self.choices(cx);
        let height =
            2. * (INSET + 1.) + QUERY + GAP + row_height * choices.len().clamp(1, 8) as f32;
        if choices.is_empty() {
            list = list.child(div().px_3().py_2().text_color(c.muted).child(
                if matches!(s.page, Page::Bookmarks) && self.bookmarks.is_empty() {
                    crate::input::shortcut(
                        "Use ⇧⌘B to bookmark the current project.",
                        "Use Ctrl+Shift+B to bookmark the current project.",
                    )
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
                Choice::Tab(_) if current && matches!(s.page, Page::Active(_)) => Icon::Check,
                Choice::Tab(id) if self.tabs.iter().any(|t| t.id == *id && t.is_terminal()) => {
                    Icon::Terminal
                }
                Choice::Themes | Choice::Theme(_) => Icon::Theme,
                Choice::Git(_) => Icon::Branch,
                Choice::Project(t) if self.bookmarks.contains(t) => Icon::Bookmark,
                Choice::Restore(..)
                | Choice::Tab(_)
                | Choice::History(_, _)
                | Choice::Draft(..)
                | Choice::Browse => Icon::Threads,
                Choice::Bookmarks => Icon::Bookmarks,
                Choice::Accounts | Choice::Setup => Icon::Account,
                Choice::Mobile => Icon::Phone,
                #[cfg(target_os = "macos")]
                Choice::ComputerUse => Icon::Sliders,
                Choice::Commands | Choice::Chrome => Icon::Commands,
                Choice::Split(panes::Split::Right) => Icon::SplitRight,
                Choice::Terminal => Icon::Terminal,
                Choice::Split(panes::Split::Down) => Icon::SplitDown,
                Choice::Sandboxes | Choice::Compute(_) | Choice::Boat(boat::Action::List) => {
                    Icon::Sandbox
                }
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
            let selection = selected.filter(|_| i == s.selected);
            let c = selection.map_or(c, |surface| ChromeColors {
                ink: surface.ink,
                muted: readable_ink(surface.badge_backdrop(), c.muted, c.muted),
                ..c
            });
            list = list.child(
                div()
                    .id(("switch", i))
                    .role(Role::Button)
                    .aria_label(title.clone())
                    .when(!host.is_empty(), |d| d.aria_description(host.clone()))
                    .px_3()
                    .h(px(row_height))
                    .flex_none()
                    .border_1()
                    .border_color(transparent_black())
                    .gap_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded_md()
                    .when(bookmarks, |d| {
                        d.relative()
                            .rounded_full()
                            .gap(px(11.))
                            .pr_2()
                            .text_size(px(typography::PRIMARY))
                            .text_color(c.ink)
                            .when_some(selection, |d, surface| {
                                d.font_weight(FontWeight::SEMIBOLD).child(surface.pill())
                            })
                    })
                    .when(!bookmarks && i == s.selected, |d| {
                        d.border_color(c.muted).bg(c.ink.opacity(0.06))
                    })
                    .when(matches!(choice, Choice::Theme(_)), |row| {
                        row.on_mouse_move(cx.listener(move |app, _, _, cx| {
                            if let Some(s) = &mut app.switcher
                                && matches!(s.page, Page::Themes(_))
                                && s.selected != i
                            {
                                s.highlight(i);
                                cx.notify();
                            }
                        }))
                    })
                    .when(current, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .when(enabled, |d| {
                        d.cursor_pointer().when(!bookmarks || i != s.selected, |d| {
                            d.hover(|d| d.bg(c.ink.opacity(0.09)))
                        })
                    })
                    .when(!enabled, |d| d.opacity(0.6))
                    .child(icon.draw(if current || selection.is_some() {
                        c.ink
                    } else {
                        c.muted
                    }))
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
                                    .when(bookmarks, |d| {
                                        d.text_size(px(typography::UI))
                                            .font_weight(FontWeight::NORMAL)
                                    })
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
        self.switcher_overlay(cx).child(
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
                .when(bookmarks, |d| {
                    d.rounded(px(22.))
                        .text_color(c.ink)
                        .bg(vertical(c.panel, end))
                })
                .child(
                    self.switcher_field(s, placeholder, true, c, cx)
                        .h(px(QUERY))
                        .px_3()
                        .gap_2()
                        .when(!bookmarks, |d| d.border_b_1().border_color(c.border))
                        .when(bookmarks, |d| {
                            d.text_size(px(typography::TITLE)).gap(px(11.))
                        }),
                )
                .child(list),
        )
    }

    pub(super) fn switcher_overlay(&self, cx: &Context<Self>) -> Div {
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
    }
}

#[cfg(test)]
mod tests {
    use super::frost;
    use crate::theme::{ChromeColors, contrast, luminance};
    use gpui::rgb;

    #[test]
    fn frost_follows_the_active_palette_and_keeps_paths_readable() {
        let dark = ChromeColors::new(None);
        for theme in [
            dark,
            ChromeColors {
                panel: rgb(0xf5f2ea),
                ink: rgb(0x252422),
                ..dark
            },
            ChromeColors {
                panel: rgb(0x123532),
                ..dark
            },
        ] {
            let (c, end) = frost(theme);
            assert_eq!(end, theme.panel);
            assert_eq!(c.selected, theme.selected);
            assert_eq!(c.border, theme.border);
            for bg in [
                c.panel,
                end,
                c.panel.blend(c.ink.opacity(0.09)),
                end.blend(c.ink.opacity(0.09)),
            ] {
                for fg in [c.ink, c.muted] {
                    assert!(contrast(luminance(bg), luminance(fg)) >= 4.5);
                }
            }
        }
    }
}
