use super::*;
use crate::{icons::Icon, theme::ChromeColors, typography};
use roder::mobile::{Action, Pairing};
use std::time::Duration;

pub(super) fn matches(query: &str) -> bool {
    [
        "quick connect mobile",
        "roder mobile",
        "pair phone",
        "iphone",
        "android",
        "qr code",
        "tailscale",
        "wi-fi",
        "wifi",
        "connect phone",
    ]
    .iter()
    .any(|term| term.contains(query))
}

pub(super) struct Dialog {
    project: PathBuf,
    backend: String,
    pending: Option<Arc<()>>,
    pairing: Option<Pairing>,
    qr: Option<Arc<RenderImage>>,
    message: Option<&'static str>,
    selected: usize,
}

#[derive(Clone, Copy)]
enum Button {
    Request(Action),
    Copy,
    Done,
}

impl Dialog {
    fn buttons(&self) -> Vec<(Button, String)> {
        let mut buttons = Vec::new();
        if self.pending.is_none() {
            if let Some(pairing) = &self.pairing {
                if pairing.active.is_some() {
                    buttons.push((Button::Done, "Done".into()));
                    buttons.push((Button::Copy, "Copy pairing link".into()));
                    buttons.push((Button::Request(Action::Stop), "Stop sharing".into()));
                } else {
                    for &ip in &pairing.addresses {
                        let network = if ip.is_private() {
                            "Local network"
                        } else {
                            "Tailscale"
                        };
                        buttons.push((
                            Button::Request(Action::Start(ip)),
                            format!("Start on {network} · {ip}"),
                        ));
                    }
                }
            }
            buttons.push((Button::Request(Action::Status), "Refresh".into()));
        }
        buttons
    }
}

// Render once, in memory. Four white modules on every side stay white in dark mode.
fn qr_image(link: &str) -> Option<Arc<RenderImage>> {
    let qr = qrcode::QrCode::new(link.as_bytes()).ok()?;
    let side = (qr.width() as u32 + 8) * 4;
    let pixels = image::RgbaImage::from_fn(side, side, |x, y| {
        let module = (x as usize / 4, y as usize / 4);
        let dark = (4..qr.width() + 4).contains(&module.0)
            && (4..qr.width() + 4).contains(&module.1)
            && qr[(module.0 - 4, module.1 - 4)] == qrcode::Color::Dark;
        let value = if dark { 0 } else { 255 };
        image::Rgba([value, value, value, 255])
    });
    Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

impl Workspace {
    pub(super) fn open_mobile(
        &mut self,
        mut picker: Switcher,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.local_checkout() else {
            return;
        };
        let backend = self
            .tabs
            .iter()
            .filter(|tab| tab.project_id == self.active_project_id() && tab.frame.is_some())
            .max_by_key(|tab| tab.id == self.active)
            .and_then(|tab| tab.frame.as_ref())
            .map(|f| f.backend.clone());
        let Some(backend) = backend else {
            drop(w.prompt(
                PromptLevel::Info,
                "Open a local chat first",
                Some("Quick Connect uses the app server for your open project."),
                &[PromptButton::ok("OK")],
                cx,
            ));
            return;
        };
        picker.open(Page::Mobile(Box::new(Dialog {
            project,
            backend,
            pending: None,
            pairing: None,
            qr: None,
            message: None,
            selected: 0,
        })));
        self.switcher = Some(picker);
        w.focus(&self.focus, cx);
        self.mobile_action(Button::Request(Action::Status), w, cx);
    }

    fn mobile_action(&mut self, button: Button, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Page::Mobile(d)) = self.switcher.as_mut().map(|s| &mut s.page) else {
            return;
        };
        if d.pending.is_some() {
            return;
        }
        let action = match button {
            Button::Done => return self.dismiss_switcher(w, cx),
            Button::Copy => {
                if let Some(active) = d.pairing.as_ref().and_then(|p| p.active.as_ref()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(active.link.clone()));
                    d.message =
                        Some("Private pairing link copied. Paste it only into Roder Mobile.");
                    cx.notify();
                }
                return;
            }
            Button::Request(action) => action,
        };
        let request = Arc::new(());
        d.pending = Some(request.clone());
        d.selected = 0;
        d.message = None;
        let project = d.project.clone();
        let backend = d.backend.clone();
        let task = self.runtime.spawn(async move {
            let pairing = tokio::time::timeout(
                Duration::from_secs(10),
                roder::mobile::request(&project, &backend, action),
            )
            .await
            .ok()?
            .ok()?;
            let qr = pairing.active.as_ref().and_then(|a| qr_image(&a.link));
            Some((pairing, qr))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await.ok().flatten();
            let _ = this.update(cx, |app, cx| {
                let Some(Page::Mobile(d)) = app.switcher.as_mut().map(|s| &mut s.page) else { return };
                if !d.pending.as_ref().is_some_and(|id| Arc::ptr_eq(id, &request)) { return; }
                d.pending = None;
                if let Some((pairing, qr)) = result {
                    d.pairing = Some(pairing);
                    d.qr = qr;
                } else {
                    d.message = Some("Could not update mobile sharing. Refresh to check its status. If this project uses an older server, restart it first.");
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    pub(super) fn mobile_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Page::Mobile(d)) = self.switcher.as_mut().map(|s| &mut s.page) else {
            return false;
        };
        let buttons = d.buttons();
        match k.key.as_str() {
            "escape" => self.dismiss_switcher(w, cx),
            "enter" => {
                if let Some(&(button, _)) = buttons.get(d.selected) {
                    self.mobile_action(button, w, cx);
                }
            }
            "up" | "down" | "tab" if !buttons.is_empty() => {
                let step = if k.key == "up" || k.modifiers.shift {
                    buttons.len() - 1
                } else {
                    1
                };
                d.selected = (d.selected + step) % buttons.len();
                cx.notify();
            }
            _ => {}
        }
        true
    }

    pub(super) fn mobile_view(&self, d: &Dialog, c: ChromeColors, cx: &Context<Self>) -> Div {
        let note = |text: &str| div().flex_none().text_color(c.muted).child(text.to_owned());
        let mut body = div()
            .id("quick-connect-mobile")
            .role(Role::Dialog)
            .track_focus(&self.focus)
            .aria_label("Quick Connect Mobile")
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .w(px(448.))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .rounded(px(16.))
            .border_1()
            .border_color(c.border)
            .bg(c.panel)
            .shadow_lg()
            .text_color(c.ink)
            .text_size(px(typography::UI))
            .line_height(px(19.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(Icon::Phone.draw(c.ink))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(typography::TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Connect Roder Mobile"),
                    )
                    .child(
                        crate::icons::button("close-mobile", Icon::Close, "Close", "Close  Esc", c)
                            .on_click(cx.listener(|app, _, w, cx| app.dismiss_switcher(w, cx))),
                    ),
            )
            .child(note(&format!("{} · {}", d.project.display(), d.backend)).truncate());
        if d.pending.is_some() {
            body = body.child("Checking mobile sharing…");
        } else if let Some(pairing) = &d.pairing {
            if let Some(active) = &pairing.active {
                if let Some(qr) = &d.qr {
                    body = body.child(
                        div().flex().flex_none().justify_center().child(
                            div()
                                .id("mobile-pairing-qr")
                                .role(Role::Image)
                                .aria_label("Private pairing QR code")
                                .rounded_lg()
                                .bg(white())
                                .p_1()
                                .child(img(qr.clone()).size(px(256.))),
                        ),
                    );
                } else {
                    body = body.child(
                        "QR unavailable. Copy the pairing link and paste it in Roder Mobile.",
                    );
                }
                body = body.child(div().text_center().font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{} · {} connected", active.endpoint, active.clients)))
                    .child("1. Join the same Wi-Fi or Tailscale network on your phone.")
                    .child("2. Open Roder Mobile, tap Scan QR Code, then scan above.")
                    .child("3. Verify the address on your phone and tap Connect.")
                    .child(note("Keep this code private. Sharing stays on when you close this panel. Stop sharing to disconnect devices and invalidate the code."));
            } else {
                body = body.child("Choose the network your phone shares with this computer.")
                    .child(note("Prefer Tailscale. Local Wi-Fi traffic is not encrypted. Anyone with the code can control this Roder server. Only start sharing on a trusted network."));
                if pairing.addresses.is_empty() {
                    body = body.child(
                        "No private IPv4 address found. Join Wi-Fi or Tailscale, then refresh.",
                    );
                }
            }
        }
        if let Some(message) = d.message {
            body = body.child(note(message));
        }
        let mut actions = div().flex().flex_none().gap_1().flex_wrap();
        for (i, (action, label)) in d.buttons().into_iter().enumerate() {
            actions = actions.child(
                control(("mobile-action", i), label)
                    .when(i == d.selected, |b| {
                        b.bg(c.selected).text_color(c.selected_ink)
                    })
                    .on_click(cx.listener(move |app, _, w, cx| app.mobile_action(action, w, cx))),
            );
        }
        self.switcher_overlay(cx)
            .items_center()
            .child(body.child(actions))
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, Switcher, qr_image};

    #[test]
    fn mobile_search_and_qr_generation() {
        for query in [
            "quick connect",
            "mobile",
            "qr",
            "tailscale",
            "iphone",
            "android",
        ] {
            let mut rows = vec![];
            Switcher::default().add_actions(query, &mut rows, None);
            assert!(matches!(rows[0].0, Choice::Mobile));
        }
        assert!(qr_image("roder://connect?payload=test").is_some());
    }
}
