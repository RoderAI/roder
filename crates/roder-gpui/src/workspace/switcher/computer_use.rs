//! Guide macOS grants for desktop tools, then restart a project server that
//! started without them.
use super::*;
use crate::{theme::ChromeColors, typography};
use onboarding::permissions::Permissions;
use roder::computer_use::{self, Restart, Server};
use std::time::Duration;

const NAMES: [(&str, &str, &str); 2] = [
    (
        "Accessibility",
        "Click and type in apps",
        "Allow Accessibility",
    ),
    (
        "Screen Recording",
        "See window contents",
        "Allow Screen Recording",
    ),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Allow(usize),
    Check,
    Restart { force: bool },
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Link {
    /// No local chat has attached, so there is no server to inspect.
    None,
    Checking,
    Unreachable,
    /// A server from before Flash could ask about its grants.
    Older,
    Known(computer_use::Permissions),
}

pub(super) struct Dialog {
    project: usize,
    server: Option<(PathBuf, String)>,
    enabled: bool,
    permissions: Permissions,
    link: Link,
    pending: Option<(Action, Arc<()>)>,
    confirm: bool,
    /// The server started while computer use was off in the config.
    config_changed: bool,
    restarting: bool,
    error: Option<&'static str>,
    selected: usize,
}

pub(super) fn matches(q: &str) -> bool {
    [
        "computer use",
        "set up computer use",
        "setup computer use",
        "permissions",
        "mac permissions",
        "screen recording",
        "accessibility",
    ]
    .iter()
    .any(|term| term.starts_with(q))
}

/// A fresh process can see a grant before one that was already running.
fn granted(flash: [bool; 2], link: Link) -> [bool; 2] {
    match link {
        Link::Known(p) => [flash[0] || p.accessibility, flash[1] || p.screen_recording],
        _ => flash,
    }
}

fn actions(
    flash: [bool; 2],
    requested: [bool; 2],
    link: Link,
    stale_config: bool,
    confirm: bool,
) -> Vec<(Action, &'static str)> {
    if link == Link::Checking {
        return vec![];
    }
    let granted = granted(flash, link);
    let mut actions = Vec::new();
    for index in 0..2 {
        if !granted[index] {
            let label = match (requested[index], index) {
                (false, _) => NAMES[index].2,
                (true, 0) => "Open Accessibility settings",
                (true, _) => "Open Screen Recording settings",
            };
            actions.push((Action::Allow(index), label));
        }
    }
    let ready = matches!(link, Link::Known(p) if p.ready());
    // Screen Recording can stay stale in this process until it restarts, so
    // offer the server restart once macOS has been asked, not only when granted.
    let asked = (0..2).all(|i| granted[i] || requested[i]);
    if (!ready || stale_config) && asked && matches!(link, Link::Older | Link::Known(_)) {
        actions.push(if confirm {
            (Action::Restart { force: true }, "Stop work and restart")
        } else {
            (Action::Restart { force: false }, "Restart project server")
        });
    }
    if ready || (link == Link::None && granted == [true; 2]) {
        actions.push((Action::Close, "Done"));
    } else {
        actions.push((Action::Check, "Check again"));
    }
    actions
}

impl Dialog {
    fn actions(&self) -> Vec<(Action, &'static str)> {
        if self.pending.is_some() {
            return vec![];
        }
        actions(
            self.permissions.allowed,
            self.permissions.requested,
            self.link,
            self.enabled && self.config_changed,
            self.confirm,
        )
    }

    fn message(&self) -> &'static str {
        if self.restarting || matches!(self.pending, Some((Action::Restart { .. }, _))) {
            return "Restarting this project's server…";
        }
        if self.confirm {
            return "Flash can't confirm this project is idle. Restarting now stops any running \
                    turns and background commands.";
        }
        let all = granted(self.permissions.allowed, self.link) == [true; 2];
        match self.link {
            Link::Checking => "Checking this project…",
            Link::Known(p) if p.ready() && !self.enabled => "Permissions are ready.",
            Link::Known(p) if p.ready() && self.config_changed => {
                "Computer use is now on. Restart this project's server to finish. Your threads \
                 and drafts reopen automatically."
            }
            Link::Known(p) if p.ready() => {
                "This project can use your Mac. Ask the agent to try again."
            }
            _ if !all => {
                "Approve the app macOS names in System Settings, then return here. If you already \
                 did, restart the project server."
            }
            Link::Known(_) | Link::Older => {
                "This project's server started before access was granted. Restart it to finish. \
                 Your threads and drafts reopen automatically."
            }
            Link::Unreachable => {
                "Couldn't reach this project's server. Reopen the local chat and check again."
            }
            Link::None => "Permissions are ready. Open a local chat to use them.",
        }
    }
}

enum Outcome {
    Status(Link),
    Restart(Restart),
}

async fn run(action: Action, project: PathBuf, backend: String) -> Result<Outcome, &'static str> {
    let Action::Restart { force } = action else {
        let link = match Server::attach(&project, &backend).await {
            Ok(server) => match server.permissions().await {
                Ok(Some(permissions)) => Link::Known(permissions),
                Ok(None) => Link::Older,
                Err(_) => Link::Unreachable,
            },
            Err(_) => Link::Unreachable,
        };
        return Ok(Outcome::Status(link));
    };
    let failed = "Couldn't restart the project server. Check again, then retry.";
    let server = Server::attach(&project, &backend)
        .await
        .map_err(|_| failed)?;
    server
        .restart(force)
        .await
        .map(Outcome::Restart)
        .map_err(|_| failed)
}

impl Workspace {
    fn computer_use(&mut self) -> Option<&mut Dialog> {
        match self.switcher.as_mut().map(|s| &mut s.page) {
            Some(Page::ComputerUse(dialog)) => Some(dialog),
            _ => None,
        }
    }

    pub(crate) fn open_computer_use(&mut self, id: usize, w: &mut Window, cx: &mut Context<Self>) {
        let project = self
            .tabs
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| self.projects.iter().find(|p| p.id == t.project_id));
        let server = project.and_then(|p| {
            let Target::Local(path) = &p.target else {
                return None;
            };
            let frame = self
                .tabs
                .iter()
                .filter(|t| t.project_id == p.id)
                .filter_map(|t| t.frame.as_ref().map(|f| (t.id, f)))
                // A terminal pane has no backend. Use another chat's server.
                .min_by_key(|(tab, _)| *tab != id)?
                .1;
            Some((path.clone(), frame.backend.clone()))
        });
        let dialog = Dialog {
            project: project.map_or(0, |p| p.id),
            server,
            enabled: computer_use::enabled(),
            permissions: Default::default(),
            link: Link::None,
            pending: None,
            confirm: false,
            config_changed: false,
            restarting: false,
            error: None,
            selected: 0,
        };
        let mut picker = Switcher::default();
        picker.open(Page::ComputerUse(Box::new(dialog)));
        self.composition = None;
        self.switcher = Some(picker);
        w.focus(&self.focus, cx);
        self.refresh_computer_use(cx);
        cx.notify();
    }

    /// Also runs when the window regains focus after System Settings.
    pub(in crate::workspace) fn refresh_computer_use(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.computer_use() else { return };
        if d.pending.is_some() {
            return;
        }
        d.permissions.refresh();
        d.enabled = computer_use::enabled();
        d.config_changed |= !d.enabled;
        d.confirm = false;
        d.error = None;
        cx.notify();
        if d.server.is_some() {
            if d.link == Link::None {
                d.link = Link::Checking;
            }
            self.computer_use_check(cx);
        }
    }

    fn computer_use_check(&mut self, cx: &mut Context<Self>) {
        let Some((marker, task)) = self.computer_use_task(Action::Check) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = finish(task).await;
            let _ = this.update(cx, |app, cx| {
                app.computer_use_result(&marker, result);
                cx.notify();
            });
        })
        .detach();
    }

    fn computer_use_restart(&mut self, force: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some((marker, task)) = self.computer_use_task(Action::Restart { force }) else {
            return;
        };
        let (project, backend) = {
            let d = self.computer_use().expect("open dialog");
            (d.project, d.server.as_ref().expect("server").1.clone())
        };
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = finish(task).await;
            let stopped = matches!(result, Ok(Outcome::Restart(Restart::Stopped)));
            let _ = this.update_in(cx, |app, w, cx| {
                // Reattach even if the dialog closed, or the threads stay dead.
                if stopped {
                    app.reattach_server(project, &backend, w, cx);
                }
                app.computer_use_result(&marker, result);
                cx.notify();
            });
            if !stopped {
                return;
            }
            // The first thread to attach starts the new server.
            for _ in 0..60 {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let done = this.update(cx, |app, cx| {
                    let Some(d) = app.computer_use() else {
                        return true;
                    };
                    if !d.restarting {
                        return true;
                    }
                    app.computer_use_check(cx);
                    false
                });
                if done.unwrap_or(true) {
                    return;
                }
            }
            let _ = this.update(cx, |app, cx| {
                if let Some(d) = app.computer_use() {
                    d.restarting = false;
                    d.link = Link::Unreachable;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn computer_use_task(&mut self, action: Action) -> Option<(Arc<()>, Work)> {
        let runtime = self.runtime.clone();
        let d = self.computer_use()?;
        if d.pending.is_some() {
            return None;
        }
        let (project, backend) = d.server.clone()?;
        let marker = Arc::new(());
        d.pending = Some((action, marker.clone()));
        d.error = None;
        let work = run(action, project, backend);
        let task =
            runtime.spawn(async move { tokio::time::timeout(Duration::from_secs(30), work).await });
        Some((marker, task))
    }

    fn computer_use_result(&mut self, marker: &Arc<()>, result: Result<Outcome, &'static str>) {
        let Some(d) = self.computer_use() else { return };
        if !d
            .pending
            .as_ref()
            .is_some_and(|(_, m)| Arc::ptr_eq(m, marker))
        {
            return;
        }
        d.pending = None;
        match result {
            // The new server is still starting. Keep polling quietly.
            Ok(Outcome::Status(Link::Unreachable)) if d.restarting => {}
            Ok(Outcome::Status(link)) => {
                d.link = link;
                d.restarting = false;
            }
            Ok(Outcome::Restart(Restart::Stopped)) => {
                d.link = Link::Checking;
                d.confirm = false;
                d.config_changed = false;
                d.restarting = true;
            }
            Ok(Outcome::Restart(Restart::NeedsConfirmation)) => d.confirm = true,
            Err(error) => {
                d.error = Some(error);
                if d.link == Link::Checking {
                    d.link = Link::Unreachable;
                }
            }
        }
        d.selected = d.selected.min(d.actions().len().saturating_sub(1));
    }

    /// Replace each thread's controller in place after its server stopped.
    fn reattach_server(
        &mut self,
        project: usize,
        backend: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(p) = self.projects.iter().find(|p| p.id == project) else {
            return;
        };
        let (panes, selected, zoomed) = (p.panes.clone(), p.selected, p.zoomed);
        let active = self.active;
        // Selecting a thread closes the switcher. Keep the dialog open.
        let switcher = self.switcher.take();
        let old: Vec<_> = self
            .tabs
            .iter()
            .filter(|t| {
                t.project_id == project
                    && !t.is_terminal()
                    && t.saved.as_ref().is_none_or(|s| s.backend == backend)
            })
            .map(|t| (t.id, t.saved.clone()))
            .collect();
        let mut ids = std::collections::HashMap::new();
        for (id, saved) in old {
            let new = self.next_id;
            ids.insert(id, new);
            self.add(project, saved, w, cx);
            // An unsaved thread is added first, a saved one last.
            let added = self.tabs.iter().position(|t| t.id == new);
            let tab = self.tabs.remove(added.expect("added thread"));
            let slot = self.tabs.iter_mut().find(|t| t.id == id);
            *slot.expect("open thread") = tab;
        }
        let current = |id: usize| ids.get(&id).copied().unwrap_or(id);
        let p = self.project_mut(project);
        if let Some(panes) = panes.remap(|id| Some(current(id))) {
            p.panes = panes;
        }
        p.selected = current(selected);
        p.zoomed = zoomed;
        self.select_thread(current(active));
        self.switcher = switcher;
        w.focus(&self.focus, cx);
    }

    fn computer_use_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Allow(index) => {
                if let Some(d) = self.computer_use() {
                    d.permissions.request(index, cx);
                }
            }
            Action::Check => self.refresh_computer_use(cx),
            Action::Restart { force } => self.computer_use_restart(force, w, cx),
            Action::Close => self.dismiss_switcher(w, cx),
        }
    }

    pub(super) fn computer_use_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(d) = self.computer_use() else {
            return false;
        };
        let actions = d.actions();
        match k.key.as_str() {
            "escape" => self.dismiss_switcher(w, cx),
            "enter" => {
                if let Some(&(action, _)) = actions.get(d.selected) {
                    self.computer_use_action(action, w, cx);
                }
            }
            "tab" | "up" | "down" if !actions.is_empty() => {
                let step = if k.key == "up" || k.modifiers.shift {
                    actions.len() - 1
                } else {
                    1
                };
                d.selected = (d.selected + step) % actions.len();
                cx.notify();
            }
            _ => {}
        }
        true
    }

    pub(super) fn computer_use_view(&self, d: &Dialog, c: ChromeColors, cx: &Context<Self>) -> Div {
        let granted = granted(d.permissions.allowed, d.link);
        let mut body = div()
            .id("computer-use-setup")
            .role(Role::Dialog)
            .aria_label("Set up computer use")
            .track_focus(&self.focus)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .w(px(460.))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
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
            .text_size(px(typography::UI))
            .line_height(px(20.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(typography::TITLE))
                            .child("Set up computer use"),
                    )
                    .child(
                        crate::icons::button(
                            "close-computer-use",
                            crate::icons::Icon::Close,
                            "Close",
                            "Close  Esc",
                            c,
                        )
                        .on_click(cx.listener(|app, _, w, cx| app.dismiss_switcher(w, cx))),
                    ),
            );
        for (index, (name, detail, _)) in NAMES.into_iter().enumerate() {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(name)
                            .child(div().text_color(c.muted).child(detail)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(c.muted)
                            .child(if granted[index] {
                                "Allowed"
                            } else {
                                "Not allowed"
                            }),
                    ),
            );
        }
        body = body.child(d.message());
        if !d.enabled {
            body = body.child(div().text_color(c.muted).child(
                "Computer use is also off in your Roder config. Under [cua], set enabled = true \
                 and backend = \"local-macos\", then check again.",
            ));
        }
        if let Some(error) = d.error {
            body = body.child(error);
        }
        let mut controls = div().flex().flex_wrap().gap_1();
        for (i, (action, label)) in d.actions().into_iter().enumerate() {
            controls = controls.child(
                control(("computer-use-action", i), label)
                    .when(i == d.selected, |b| {
                        b.bg(c.selected).text_color(c.selected_ink)
                    })
                    .on_click(
                        cx.listener(move |app, _, w, cx| app.computer_use_action(action, w, cx)),
                    ),
            );
        }
        self.switcher_overlay(cx)
            .items_center()
            .child(body.child(controls))
    }
}

type Work =
    tokio::task::JoinHandle<Result<Result<Outcome, &'static str>, tokio::time::error::Elapsed>>;

async fn finish(task: Work) -> Result<Outcome, &'static str> {
    task.await
        .ok()
        .and_then(Result::ok)
        .unwrap_or(Err("The project server didn't respond. Check again."))
}

#[cfg(test)]
mod tests {
    use super::{Action, Link, actions, granted};
    use roder::computer_use::Permissions;

    fn first(flash: [bool; 2], requested: [bool; 2], link: Link, confirm: bool) -> Action {
        actions(flash, requested, link, false, confirm)[0].0
    }

    #[test]
    fn setup_moves_from_grants_to_server_restart_to_done() {
        let none = Link::Known(Permissions::default());
        let ready = Link::Known(Permissions {
            accessibility: true,
            screen_recording: true,
        });
        let (no, yes) = ([false; 2], [true; 2]);
        assert_eq!(first(no, no, none, false), Action::Allow(0));
        assert_eq!(first([true, false], no, none, false), Action::Allow(1));
        // Granted to Flash, but the running server is stale or cannot say.
        for link in [none, Link::Older] {
            let restart = |force| Action::Restart { force };
            assert_eq!(first(yes, no, link, false), restart(false));
            assert_eq!(first(yes, no, link, true), restart(true));
        }
        assert_eq!(first(yes, no, ready, false), Action::Close);
        // Flash's own Screen Recording status can lag behind a new server's.
        assert_eq!(granted(no, ready), yes);
        assert_eq!(first(no, yes, ready, false), Action::Close);
        assert!(
            actions(no, yes, none, false, false)
                .iter()
                .any(|(a, _)| *a == Action::Restart { force: false })
        );
        assert_eq!(
            actions(yes, no, ready, true, false)[0].0,
            Action::Restart { force: false }
        );
        assert!(actions(yes, no, Link::Checking, false, false).is_empty());
    }
}
