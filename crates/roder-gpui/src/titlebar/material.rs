//! AppKit supplies the glass and GPUI paints the controls above it. Keep a
//! single attachment for the window, including when switching project tabs.
use super::HEIGHT;
use crate::theme::{ChromeColors, luminance, readable_ink};
use gpui::{prelude::*, *};

#[derive(Default)]
pub(crate) struct Material {
    translucent: bool,
    glass: Option<NativeView>,
}

impl Material {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let mut material = Self::default();
        material.refresh(window, cx);
        material
    }

    pub fn refresh(&mut self, window: &mut Window, cx: &mut App) {
        #[cfg(target_os = "macos")]
        let enabled = {
            let prefs = objc2_app_kit::NSWorkspace::sharedWorkspace();
            !prefs.accessibilityDisplayShouldReduceTransparency()
                && !prefs.accessibilityDisplayShouldIncreaseContrast()
        };
        #[cfg(not(target_os = "macos"))]
        let enabled = false;
        if enabled == self.translucent {
            return;
        }
        self.translucent = enabled;
        if enabled {
            window.set_background_appearance(WindowBackgroundAppearance::Blurred);
            self.glass = native_glass(window, cx);
        } else {
            self.glass = None;
            window.set_background_appearance(WindowBackgroundAppearance::Opaque);
        }
    }

    pub fn group_padding(&self) -> Pixels {
        px(if self.translucent { 4. } else { 0. })
    }

    pub fn track_fill(&self, track: Rgba) -> Rgba {
        if self.translucent {
            track.opacity(0.68)
        } else {
            track
        }
    }

    pub fn colors(&self, c: ChromeColors) -> ChromeColors {
        if !self.translucent {
            return c;
        }
        // Estimate the lowest contrast beneath the controls. The desktop can
        // be pure white behind a dark theme, or black behind a light theme.
        let (desktop, edge) = if luminance(c.panel) > 0.179 {
            (rgb(0), 1)
        } else {
            (rgb(0xffffff), 0)
        };
        let backdrop = desktop
            .blend(bar_stops(c.panel)[edge])
            .blend(group_stops(c.panel)[edge]);
        ChromeColors {
            ink: readable_ink(backdrop, c.ink, c.ink),
            muted: readable_ink(backdrop, c.muted, c.muted),
            ..c
        }
    }

    pub fn group(&self, c: ChromeColors) -> Div {
        let row = div().flex_none().flex().items_center().gap_1();
        if !self.translucent {
            return row;
        }
        let light = luminance(c.panel) > 0.179;
        let highlight = if light { 0.73 } else { 0.24 };
        let [top, bottom] = group_stops(c.panel);
        row.h(px(super::GROUP_HEIGHT))
            .px(self.group_padding())
            .rounded_full()
            .bg(vertical(top, bottom))
            .shadow(vec![
                BoxShadow::new(px(0.), px(1.), black().opacity(0.16)).blur_radius(px(3.)),
                BoxShadow::new(px(0.), px(1.), white().opacity(highlight)).inset(),
                BoxShadow::new(px(0.), px(-1.), black().opacity(0.16)).inset(),
            ])
    }

    pub fn glass_layer(&self, split: bool) -> Option<Div> {
        // A NativeView cuts through earlier GPUI paint. Keep one attachment
        // behind both the bar and the exposed space between opaque panes.
        self.glass.clone().map(|glass| {
            div()
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .map(|d| if split { d.h_full() } else { d.h(px(HEIGHT)) })
                .child(glass)
        })
    }

    pub fn workspace_fill(&self, ground: Rgba, split: bool) -> Rgba {
        if self.translucent && split {
            ground.opacity(0.)
        } else {
            ground
        }
    }

    pub fn wrap(&self, controls: Div, c: ChromeColors) -> Div {
        let bar = div().relative().flex_none().w_full().h(px(HEIGHT));
        if !self.translucent {
            return bar.child(controls.bg(c.panel).border_b_1().border_color(c.border));
        }
        let [top, bottom] = bar_stops(c.panel);
        bar.child(
            controls
                .occlude()
                .bg(vertical(top, bottom))
                .border_b_1()
                .border_color(c.ink.opacity(0.15))
                .shadow(vec![
                    BoxShadow::new(px(0.), px(1.), white().opacity(0.18)).inset(),
                    BoxShadow::new(px(0.), px(-1.), black().opacity(0.10)).inset(),
                ]),
        )
    }
}

fn bar_stops(panel: Rgba) -> [Rgba; 2] {
    let light = luminance(panel) > 0.179;
    [
        panel
            .blend(rgb(0xffffff).opacity(if light { 0.4 } else { 0.04 }))
            .opacity(0.75),
        panel
            .blend(rgb(0).opacity(if light { 0.03 } else { 0.16 }))
            .opacity(0.8),
    ]
}

pub(crate) fn group_stops(panel: Rgba) -> [Rgba; 2] {
    let light = luminance(panel) > 0.179;
    [
        panel
            .blend(rgb(0xffffff).opacity(if light { 0.7 } else { 0.12 }))
            .opacity(0.74),
        panel.opacity(0.82),
    ]
}

pub(crate) fn vertical(top: Rgba, bottom: Rgba) -> Background {
    linear_gradient(
        180.,
        linear_color_stop(top, 0.),
        linear_color_stop(bottom, 1.),
    )
}

#[cfg(target_os = "macos")]
fn native_glass(window: &mut Window, cx: &mut App) -> Option<NativeView> {
    use objc2_app_kit::{NSGlassEffectView, NSGlassEffectViewStyle};
    use std::ptr::NonNull;

    if !objc2::available!(macos = 26.0) {
        return None;
    }
    let glass = NSGlassEffectView::new(objc2::MainThreadMarker::new()?);
    glass.setStyle(NSGlassEffectViewStyle::Clear);
    glass.setCornerRadius(0.);
    // SAFETY: This is a live, unattached NSView on the main thread. GPUI
    // retains it and manages its frame and lifetime until the handle is dropped.
    unsafe { NativeView::new(NonNull::from(&*glass).cast(), window, cx) }.ok()
}

#[cfg(not(target_os = "macos"))]
fn native_glass(_: &mut Window, _: &mut App) -> Option<NativeView> {
    None
}

#[cfg(test)]
mod tests {
    use super::{Material, bar_stops, group_stops};
    use crate::theme::{ChromeColors, contrast, luminance};
    use gpui::{px, rgb};

    #[test]
    fn solid_bar_preserves_theme_and_control_widths() {
        let solid = Material::default();
        let c = ChromeColors::new(None);
        assert_eq!(solid.colors(c).muted, c.muted);
        assert_eq!(solid.colors(c).ink, c.ink);
        assert_eq!(solid.track_fill(c.panel), c.panel);
        assert_eq!(solid.group_padding(), px(0.));
        assert_eq!(solid.workspace_fill(c.panel, true), c.panel);
    }

    #[test]
    fn glass_controls_remain_legible_over_light_and_dark_desktops() {
        let glass = Material {
            translucent: true,
            glass: None,
        };
        let dark = ChromeColors::new(None);
        assert_eq!(glass.workspace_fill(dark.panel, true).a, 0.);
        assert_eq!(glass.workspace_fill(dark.panel, false), dark.panel);
        let light = ChromeColors {
            panel: rgb(0xf0eee6),
            ink: rgb(0x1f1f1f),
            muted: rgb(0x747471),
            ..dark
        };
        for theme in [
            dark,
            light,
            ChromeColors {
                panel: rgb(0x20242b),
                ..dark
            },
        ] {
            let c = glass.colors(theme);
            for desktop in [rgb(0), rgb(0xffffff)] {
                for edge in 0..2 {
                    let bar = desktop.blend(bar_stops(c.panel)[edge]);
                    let group = bar.blend(group_stops(c.panel)[edge]);
                    for ink in [c.ink, c.muted] {
                        assert!(contrast(luminance(group), luminance(ink)) >= 4.5);
                    }
                }
            }
        }
    }
}
