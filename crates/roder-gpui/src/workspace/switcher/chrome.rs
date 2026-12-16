mod install;

use super::*;
use crate::{theme::ChromeColors, typography};
use roder::browser::Browser;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Check,
    Setup,
    Prepare,
    Copy,
    Pair,
    Enable,
    Verify,
    Close,
}

pub(super) struct Dialog {
    project: PathBuf,
    backend: String,
    pending: Option<(Action, Arc<()>)>,
    status: Option<(bool, bool)>,
    folder: Option<PathBuf>,
    error: Option<&'static str>,
    selected: usize,
}

impl Dialog {
    fn actions(&self) -> Vec<(Action, &'static str)> {
        use self::Action::*;
        let mut actions = match (self.pending.is_some(), self.status, self.folder.is_some()) {
            (true, _, _) => vec![],
            (_, Some((true, true)), _) => vec![(Close, "Done")],
            (_, Some((true, false)), _) => vec![(Enable, "Enable Chrome tools")],
            (_, Some((false, _)), true) => {
                vec![
                    (Pair, "Pair Chrome"),
                    (Prepare, "Show folder again"),
                    (Copy, "Copy address"),
                ]
            }
            (_, Some((false, _)), false) => vec![
                (Prepare, "Set up Chrome"),
                (Pair, "Already installed? Pair"),
            ],
            _ => vec![],
        };
        if self.pending.is_none() {
            actions.push((Check, "Refresh"));
        }
        actions
    }
}

enum Outcome {
    Status(bool, bool),
    Prepared(PathBuf),
    Pairing(String),
}

async fn run(action: Action, project: PathBuf, backend: String) -> Result<Outcome, &'static str> {
    use self::Action::*;
    if action == Prepare {
        return install::prepare().await.map(Outcome::Prepared)
            .map_err(|_| "Could not download, verify or unpack the Roder extension. Check network access and disk space, then try again.");
    }
    let unavailable =
        "Could not reach this project's Chrome tools. Reopen the local chat and refresh.";
    let browser = Browser::attach(&project, &backend)
        .await
        .map_err(|_| unavailable)?;
    if action == Pair {
        return browser.pair_url().await.map(Outcome::Pairing).map_err(
            |_| "Could not start local browser pairing. Restart this project and try again.",
        );
    }
    for _ in 0..20 {
        let status = browser
            .status(action == Enable)
            .await
            .map_err(|_| unavailable)?;
        if action != Verify || status.connected {
            return Ok(Outcome::Status(status.connected, status.enabled));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Err(
        "No connection yet. Check that Roder Flash is enabled in the Chrome profile that opened the pairing page, then pair again.",
    )
}

impl Workspace {
    pub(crate) fn open_chrome_setup(
        &mut self,
        id: usize,
        prepare: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        let Some(project) = self.projects.iter().find(|p| p.id == tab.project_id) else {
            return;
        };
        let Target::Local(path) = &project.target else {
            return;
        };
        let Some(frame) = tab.frame.as_ref().or_else(|| {
            self.tabs
                .iter()
                .filter(|t| t.project_id == project.id)
                .find_map(|t| t.frame.as_ref())
        }) else {
            drop(w.prompt(
                PromptLevel::Info,
                "Open a local chat first",
                Some("Chrome pairs with the server for this project."),
                &[PromptButton::ok("OK")],
                cx,
            ));
            return;
        };
        let mut picker = Switcher::default();
        picker.open(Page::Chrome(Box::new(Dialog {
            project: path.clone(),
            backend: frame.backend.clone(),
            pending: None,
            status: None,
            folder: None,
            error: None,
            selected: 0,
        })));
        self.switcher = Some(picker);
        w.focus(&self.focus, cx);
        self.chrome_request(
            if prepare {
                Action::Setup
            } else {
                Action::Check
            },
            cx,
        );
    }

    fn chrome_request(&mut self, action: Action, cx: &mut Context<Self>) {
        let Some(Page::Chrome(d)) = self.switcher.as_mut().map(|s| &mut s.page) else {
            return;
        };
        if d.pending.is_some() {
            return;
        }
        let marker = Arc::new(());
        d.pending = Some((action, marker.clone()));
        d.error = None;
        d.selected = 0;
        let work = run(action, d.project.clone(), d.backend.clone());
        let task = self
            .runtime
            .spawn(async move { tokio::time::timeout(Duration::from_secs(40), work).await });
        cx.spawn(async move |this, cx| {
            let result = task
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or(Err("Setup timed out. Refresh to try again."));
            let _ = this.update(cx, |app, cx| {
                let Some(Page::Chrome(d)) = app.switcher.as_mut().map(|s| &mut s.page) else {
                    return;
                };
                if !d
                    .pending
                    .as_ref()
                    .is_some_and(|(_, m)| Arc::ptr_eq(m, &marker))
                {
                    return;
                }
                d.pending = None;
                let missing =
                    "Could not open Google Chrome. Install Chrome 116 or newer and try again.";
                match result {
                    Ok(Outcome::Status(connected, enabled)) => {
                        d.status = Some((connected, enabled));
                        if !connected && action == Action::Setup {
                            app.chrome_request(Action::Prepare, cx);
                        }
                    }
                    Ok(Outcome::Prepared(folder)) => {
                        if !install::open("chrome://extensions/", cx) {
                            d.error = Some(missing);
                        }
                        cx.reveal_path(&folder);
                        d.folder = Some(folder);
                    }
                    Ok(Outcome::Pairing(url)) => {
                        if install::open(&url, cx) {
                            app.chrome_request(Action::Verify, cx);
                        } else {
                            d.error = Some(missing);
                        }
                    }
                    Err(message) => d.error = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn chrome_action(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if action == Action::Copy {
            cx.write_to_clipboard(ClipboardItem::new_string("chrome://extensions".into()));
        } else if action == Action::Close {
            self.dismiss_switcher(w, cx);
        } else {
            self.chrome_request(action, cx);
        }
    }

    pub(super) fn chrome_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Page::Chrome(d)) = self.switcher.as_mut().map(|s| &mut s.page) else {
            return false;
        };
        let actions = d.actions();
        match k.key.as_str() {
            "escape" => self.dismiss_switcher(w, cx),
            "enter" => {
                if let Some(&(action, _)) = actions.get(d.selected) {
                    self.chrome_action(action, w, cx);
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

    pub(super) fn chrome_view(&self, d: &Dialog, c: ChromeColors, cx: &Context<Self>) -> Div {
        use self::Action::*;
        let mut body = div()
            .id("chrome-setup")
            .role(Role::Dialog)
            .aria_label("Roder for Chrome")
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
                            .child("Roder for Chrome"),
                    )
                    .child(
                        crate::icons::button(
                            "close-chrome",
                            crate::icons::Icon::Close,
                            "Close",
                            "Close  Esc",
                            c,
                        )
                        .on_click(cx.listener(|app, _, w, cx| app.dismiss_switcher(w, cx))),
                    ),
            )
            .child(div().truncate().text_color(c.muted).child(format!(
                "{} · {}",
                d.project.display(),
                d.backend
            )));
        if let Some((action, _)) = d.pending {
            body = body.child(match action {
                Prepare => "Downloading and verifying Roder Flash for Chrome…",
                Pair | Verify => "Waiting for Chrome to connect…",
                _ => "Checking Chrome…",
            });
        } else if let Some((connected, enabled)) = d.status {
            if connected {
                body = body.child(if enabled {
                    "Chrome is connected. You can retry the browser task."
                } else {
                    "Chrome is paired, but browser tools are disabled for this session."
                });
            } else {
                body = body.child("Chrome is not connected to this project.");
                if let Some(folder) = &d.folder {
                    body = body.child("1. In Chrome, open chrome://extensions and turn on Developer mode.")
                        .child("2. Choose Load unpacked and select the highlighted folder. Keep it in place.")
                        .child(div().text_color(c.muted).child(folder.display().to_string()))
                        .child("3. Return here and choose Pair Chrome. Roder handles the connection automatically.");
                } else {
                    body = body.child("Roder will download and verify the extension, then show you the folder to load in Chrome. Chrome requires your approval.");
                }
                body = body.child(div().text_color(c.muted).child("Pair only a trusted Chrome profile. Roder can read and interact with signed-in tabs. Pairing also grants the extension access to this project server."));
            }
        }
        if let Some(error) = d.error {
            body = body.child(error);
        }
        let mut controls = div().flex().flex_wrap().gap_1();
        for (i, (action, label)) in d.actions().into_iter().enumerate() {
            controls = controls.child(
                control(("chrome-action", i), label)
                    .when(i == d.selected, |b| {
                        b.bg(c.selected).text_color(c.selected_ink)
                    })
                    .on_click(cx.listener(move |app, _, w, cx| app.chrome_action(action, w, cx))),
            );
        }
        self.switcher_overlay(cx)
            .items_center()
            .child(body.child(controls))
    }
}
