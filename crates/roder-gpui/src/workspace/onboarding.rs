use super::*;
use crate::{icons::Icon, theme::ChromeColors, titlebar};
use std::path::Path;

#[cfg(target_os = "macos")]
pub(super) mod permissions;

const MARKER: &str = "flash-setup.json";

pub(super) fn first_run(dir: &Path, args: &[String], tabs: &[SavedTab]) -> bool {
    args.is_empty()
        && tabs.is_empty()
        && dir.parent().is_some_and(|root| !root.join(MARKER).exists())
}

#[derive(Default)]
pub(super) struct Setup {
    agents: Option<(bool, bool)>,
    probe: Option<Task<()>>,
    #[cfg(target_os = "macos")]
    permissions: permissions::Permissions,
}

#[derive(Clone, Copy)]
enum Action {
    Codex,
    Claude,
    Providers,
    Skip,
}

impl Action {
    fn backend(self, local_codex: bool) -> Option<&'static str> {
        match self {
            Self::Skip => None,
            Self::Codex if local_codex => Some("codex"),
            Self::Claude => Some("claude-code"),
            Self::Codex | Self::Providers => Some("roder"),
        }
    }
}

fn keyboard(button: Stateful<Div>, c: ChromeColors) -> Stateful<Div> {
    button.focusable().tab_stop(true).focus_visible(move |s| {
        s.bg(c.selected)
            .text_color(c.selected_ink)
            .border_color(c.ink)
    })
}

impl Workspace {
    pub(super) fn show_setup(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.setup = Some(Setup::default());
        w.focus(&self.focus, cx);
        self.refresh_setup(cx);
    }

    pub(super) fn refresh_setup(&mut self, cx: &mut Context<Self>) {
        let Some(setup) = &mut self.setup else { return };
        #[cfg(target_os = "macos")]
        setup.permissions.refresh();
        setup.agents = None;
        let probe = self.runtime.spawn(roder::desktop_agents());
        setup.probe = Some(cx.spawn(async move |this, cx| {
            let agents = probe.await.unwrap_or_default();
            let _ = this.update(cx, |app, cx| {
                if let Some(setup) = &mut app.setup {
                    setup.agents = Some(agents);
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    fn finish_setup(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        let Some(setup) = self.setup.take() else {
            return;
        };
        if let Err(e) = session::save_json(self.dir.parent().unwrap(), MARKER, &true) {
            eprintln!("Save Flash setup: {e}");
        }
        let project = self.active_project_id();
        if let Some(backend) = action.backend(setup.agents.is_some_and(|(signed_in, _)| signed_in))
        {
            let project = if project == 0 {
                self.project_for(self.launch.clone())
            } else {
                project
            };
            let args = roder::desktop_backend_args(&self.args, backend);
            self.add_with_args(project, None, args, w, cx);
            if backend == "roder" {
                self.send(NativeInput::Accounts);
            }
        } else if project == 0 {
            self.open_project(self.launch.clone(), w, cx);
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn setup_view(
        &self,
        setup: &Setup,
        w: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let tab = self.tabs.iter().find(|tab| tab.id == self.active);
        let frame = tab.and_then(|tab| tab.frame.as_deref());
        let c = ChromeColors::new(frame);
        let ground = frame
            .and_then(|f| f.background)
            .map_or(GROUND, |color| crate::theme::color(color, GROUND));
        let controls = titlebar::controls(w, c, cx);
        let target = self
            .projects
            .iter()
            .find(|p| p.id == self.active_project_id())
            .map_or(&self.launch, |p| &p.target);
        let row = |icon: Icon,
                   title: &'static str,
                   detail: &'static str,
                   button: &'static str,
                   action: Action| {
            keyboard(div().id(title), c)
                .role(Role::Button)
                .aria_label(format!("{title}: {detail}. {button}"))
                .flex()
                .items_center()
                .gap_3()
                .p_3()
                .rounded_lg()
                .bg(c.panel)
                .border_1()
                .border_color(c.border)
                .cursor_pointer()
                .hover(|d| d.bg(c.selected))
                .child(icon.draw(c.ink).size(px(19.)))
                .child(
                    div()
                        .flex_1()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(div().text_color(c.muted).child(detail)),
                )
                .child(button)
                .on_click(cx.listener(move |app, _, w, cx| app.finish_setup(action, w, cx)))
        };
        let mut card = div()
            .w_full()
            .max_w(px(560.))
            .flex()
            .flex_col()
            .gap_2()
            .p_5()
            .child(
                div()
                    .text_size(px(26.))
                    .line_height(px(36.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Welcome to Roder Flash"),
            )
            .child(
                div()
                    .text_color(c.muted)
                    .truncate()
                    .child(format!("New session in {}", target.detail())),
            );
        #[cfg(target_os = "macos")]
        {
            card = card.child(setup.permissions.view(c, cx));
        }
        card = card.child(
            div()
                .mt_2()
                .flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Choose an agent"),
                )
                .child(
                    keyboard(control("setup-refresh", "Check again"), c)
                        .text_color(c.muted)
                        .on_click(cx.listener(|app, _, _, cx| app.refresh_setup(cx))),
                ),
        );
        card = if let Some((signed_in, _)) = setup.agents {
            let (detail, button) = if signed_in {
                ("Use your local Codex sign-in", "Start")
            } else {
                ("Sign in to Codex through Accounts", "Sign in")
            };
            card.child(row(
                Icon::Conversation,
                "Codex",
                detail,
                button,
                Action::Codex,
            ))
        } else {
            card.child(
                div()
                    .p_3()
                    .text_color(c.muted)
                    .child("Checking local Codex sign-in..."),
            )
        };
        card = if matches!(setup.agents, Some((_, true))) {
            card.child(row(
                Icon::Terminal,
                "Claude Code",
                "Use the installed Claude CLI",
                "Start",
                Action::Claude,
            ))
        } else {
            card.child(
                div()
                    .rounded_lg()
                    .border_1()
                    .border_color(c.border)
                    .p_3()
                    .child("Claude Code")
                    .child(div().text_color(c.muted).child(if setup.agents.is_none() {
                        "Checking for the Claude CLI..."
                    } else {
                        "Install Claude Code, run claude to sign in, then check again."
                    })),
            )
        };
        card = card
            .child(row(
                Icon::Account,
                "Other providers",
                "Manage accounts and models in Roder",
                "Choose",
                Action::Providers,
            ))
            .child(
                div().flex().justify_center().mt_2().child(
                    keyboard(
                        control(
                            "setup-skip",
                            if tab.is_some() {
                                "Back to workspace"
                            } else {
                                "Skip for now"
                            },
                        ),
                        c,
                    )
                    .text_color(c.muted)
                    .on_click(cx.listener(|app, _, w, cx| app.finish_setup(Action::Skip, w, cx))),
                ),
            );
        div()
            .id("flash-setup")
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(ground))
            .text_color(c.ink)
            .text_size(px(14.))
            .line_height(px(20.))
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|app, e: &KeyDownEvent, w, cx| {
                match e.keystroke.key.as_str() {
                    "escape" => app.finish_setup(Action::Skip, w, cx),
                    "tab" if e.keystroke.modifiers.shift => w.focus_prev(cx),
                    "tab" => w.focus_next(cx),
                    _ => return,
                }
                w.prevent_default();
                cx.stop_propagation();
            }))
            .child(
                div()
                    .flex()
                    .h(px(36.))
                    .flex_none()
                    .children(controls.left)
                    .child(titlebar::drag_area(div().flex_1().h_full(), w))
                    .children(controls.right),
            )
            .child(
                div()
                    .id("setup-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .min_h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(card),
                    ),
            )
            .children(titlebar::resize_edges(w))
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, MARKER, SavedTab, first_run, session};

    #[test]
    fn session_routes_respect_local_sign_in() {
        assert_eq!(Action::Codex.backend(true), Some("codex"));
        assert_eq!(Action::Codex.backend(false), Some("roder"));
        assert_eq!(Action::Claude.backend(true), Some("claude-code"));
        assert_eq!(Action::Providers.backend(true), Some("roder"));
        assert_eq!(Action::Skip.backend(false), None);
    }

    #[test]
    fn setup_is_shared_across_projects_but_not_config_roots() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("project");
        assert!(first_run(&project, &[], &[]));
        assert!(!first_run(&project, &["resume".into()], &[]));
        let saved: SavedTab =
            serde_json::from_str(r#"{"thread":"existing","backend":"roder"}"#).unwrap();
        assert!(!first_run(&project, &[], &[saved]));
        session::save_json(root.path(), MARKER, &true).unwrap();
        assert!(!first_run(&root.path().join("other"), &[], &[]));
        assert!(first_run(&root.path().join("another/root"), &[], &[]));
    }
}
