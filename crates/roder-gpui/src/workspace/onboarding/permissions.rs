use super::*;
use std::ffi::c_void;

type CFRef = *const c_void;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: CFRef;
    fn AXIsProcessTrustedWithOptions(options: CFRef) -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: CFRef;
    fn CFDictionaryCreate(
        allocator: CFRef,
        keys: *const CFRef,
        values: *const CFRef,
        count: isize,
        key_callbacks: CFRef,
        value_callbacks: CFRef,
    ) -> CFRef;
    fn CFRelease(value: CFRef);
}

#[derive(Default)]
pub(in crate::workspace) struct Permissions {
    pub allowed: [bool; 2],
    pub requested: [bool; 2],
}

impl Permissions {
    pub(in crate::workspace) fn refresh(&mut self) {
        // This check is non-interactive. Only the buttons below prompt.
        let current = roder::computer_use::Permissions::current();
        self.allowed = [current.accessibility, current.screen_recording];
    }

    pub(in crate::workspace) fn request(&mut self, index: usize, cx: &mut Context<Workspace>) {
        if self.requested[index] {
            cx.open_url(if index == 0 {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
            } else {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
            });
            return;
        }
        self.requested[index] = true;
        // The single key and value are process-lifetime framework constants.
        unsafe {
            if index == 0 {
                let null = std::ptr::null();
                let options = CFDictionaryCreate(
                    null,
                    &kAXTrustedCheckOptionPrompt,
                    &kCFBooleanTrue,
                    1,
                    null,
                    null,
                );
                if !options.is_null() {
                    AXIsProcessTrustedWithOptions(options);
                    CFRelease(options);
                }
            } else {
                CGRequestScreenCaptureAccess();
            }
        }
        self.refresh();
        cx.notify();
    }

    pub(super) fn view(&self, c: ChromeColors, cx: &Context<Workspace>) -> Div {
        let mut section = div()
            .mt_2()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Mac permissions (optional)"),
            )
            .child(div().text_color(c.muted).child(
                "For computer use only. Approve the app named by macOS in Privacy & Security.",
            ));
        for (index, (name, detail)) in [
            ("Accessibility", "Click and type in apps"),
            ("Screen Recording", "See window contents"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = div().flex().items_center().gap_2().py_1().child(
                div()
                    .flex_1()
                    .child(name)
                    .child(div().text_color(c.muted).child(detail)),
            );
            section = section.child(if self.allowed[index] {
                row.child(div().text_color(c.muted).child("Allowed"))
            } else {
                let label = if self.requested[index] {
                    "Open Settings"
                } else {
                    "Allow"
                };
                row.child(
                    keyboard(control(name, label), c)
                        .aria_label(format!("{label}: {name}"))
                        .border_1()
                        .border_color(c.border)
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(setup) = &mut app.setup {
                                setup.permissions.request(index, cx);
                            }
                        })),
                )
            });
        }
        section.when(self.requested[1] && !self.allowed[1], |d| {
            d.child(
                div()
                    .text_color(c.muted)
                    .child("After approval, quit and reopen Flash if macOS asks."),
            )
        })
    }
}
