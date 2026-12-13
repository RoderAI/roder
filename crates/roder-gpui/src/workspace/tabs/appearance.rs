//! The rim, face and glint paint behind the tab's fixed-size hit targets.
use super::Label;
use crate::icons::Icon;
use crate::theme::{ChromeColors, luminance, readable_ink};
use crate::typography;
use gpui::{prelude::*, *};
use std::time::Duration;

pub(super) const HEIGHT: f32 = 32.;

fn vertical(top: Rgba, bottom: Rgba) -> Background {
    linear_gradient(
        180.,
        linear_color_stop(top, 0.),
        linear_color_stop(bottom, 1.),
    )
}

pub(super) fn track(c: ChromeColors) -> Rgba {
    c.panel.blend(c.ink.opacity(0.05))
}

#[derive(Clone, Copy)]
pub(super) struct Surface {
    rim: [Rgba; 2],
    face: [Rgba; 2],
    pub ink: Rgba,
    pub focus: Rgba,
    light: bool,
}

impl Surface {
    pub fn new(c: ChromeColors, color: Option<Label>) -> Self {
        let base = color.map_or(c.selected, |label| {
            c.selected.blend(label.ink(c.selected).opacity(0.14))
        });
        let light = luminance(base) > 0.179;
        let warm = rgb(0xfff9ed);
        let shade = rgb(0);
        let (rim, face) = if light {
            (
                [
                    base.blend(shade.opacity(0.13)),
                    base.blend(shade.opacity(0.28)),
                ],
                [
                    base.blend(warm.opacity(0.44)),
                    base.blend(shade.opacity(0.025)),
                ],
            )
        } else {
            (
                [
                    base.blend(warm.opacity(0.39)),
                    base.blend(warm.opacity(0.15)),
                ],
                [
                    base.blend(warm.opacity(0.115)),
                    base.blend(warm.opacity(0.045)),
                ],
            )
        };
        // Don't let a mid-tone face cross the light/dark foreground threshold.
        let face =
            if (!light && luminance(face[0]) > 0.179) || (light && luminance(face[1]) <= 0.179) {
                [base, base]
            } else {
                face
            };
        let ink = readable_ink(
            if light { face[1] } else { face[0] },
            c.selected_ink,
            c.selected_ink,
        );
        Self {
            rim,
            face,
            ink,
            focus: readable_ink(track(c), c.ink, c.ink),
            light,
        }
    }

    pub fn badge_backdrop(self) -> Rgba {
        if self.light {
            self.face[1]
        } else {
            self.face[0]
        }
    }

    pub fn pill(self) -> Div {
        let highlight = if self.light { 0.85 } else { 0.14 };
        div()
            .absolute()
            .inset_0()
            .rounded_full()
            .bg(vertical(self.rim[0], self.rim[1]))
            .shadow(vec![
                BoxShadow::new(px(0.), px(1.), black().opacity(0.23)).blur_radius(px(3.)),
            ])
            .child(
                div()
                    .absolute()
                    .inset(px(1.))
                    .rounded_full()
                    .bg(vertical(self.face[0], self.face[1]))
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(1.), white().opacity(highlight))
                            .blur_radius(px(3.))
                            .inset(),
                    ]),
            )
    }

    pub fn selected(self, id: usize) -> Div {
        // A single reflection crosses the straight portion of the upper rim.
        // GPUI renders its final, stationary state when Reduce Motion is on.
        let edge = if self.light { 1. } else { 0. };
        let shine = div()
            .absolute()
            .h(px(1.))
            .top(px(edge))
            .left(px(HEIGHT / 2.))
            .right(px(HEIGHT / 2.))
            .with_animation(
                ("selection-glint", id),
                Animation::new(Duration::from_millis(380)),
                |line, t| {
                    let intensity = (4. * t * (1. - t)).clamp(0., 1.);
                    if intensity == 0. {
                        return line;
                    }
                    let peak = white().opacity(0.62 * intensity);
                    let fade = white().opacity(0.);
                    let half = |a, b| {
                        div().flex_1().h_full().bg(linear_gradient(
                            90.,
                            linear_color_stop(a, 0.),
                            linear_color_stop(b, 1.),
                        ))
                    };
                    line.child(
                        div()
                            .absolute()
                            .h_full()
                            .w(relative(0.42))
                            .left(relative(0.58 * t))
                            .flex()
                            .child(half(fade, peak))
                            .child(half(peak, fade)),
                    )
                },
            );
        self.pill().child(shine)
    }
}

pub(super) fn divider(c: ChromeColors) -> Div {
    div()
        .absolute()
        .left(px(-2.))
        .top(px(8.))
        .w(px(1.))
        .h(px(14.))
        .bg(c.ink.opacity(0.18))
}

fn label_badge_colors(label: Label, surface: Rgba) -> (Rgba, Rgba) {
    let fill = label.ink(surface);
    (fill, readable_ink(fill, rgb(0xffffff), rgb(0x161616)))
}

/// Keep labels still when Command reveals number shortcuts over the icons.
pub(super) fn badge(
    remote: bool,
    number: Option<usize>,
    ink: Rgba,
    surface: Rgba,
    color: Option<Label>,
) -> Div {
    let slot = div()
        .w(px(20.))
        .h(px(18.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .mr(px(2.))
        .rounded(px(5.));
    let shortcut = |slot: Div, number: usize, foreground: Rgba| {
        slot.text_size(px(typography::SMALL))
            .text_color(foreground)
            .font_weight(FontWeight::MEDIUM)
            .child(number.to_string())
    };
    // Keep the label in the same slot for local, SSH and shortcut badges.
    // The trailing dot remains reserved for the project's activity state.
    if let Some(label) = color {
        let (fill, foreground) = label_badge_colors(label, surface);
        let slot = slot.bg(fill);
        if let Some(number) = number {
            return shortcut(slot, number, foreground);
        }
        let glyph = if remote { Icon::Terminal } else { Icon::Folder };
        return slot.child(glyph.draw(foreground).size(px(14.)));
    }
    if let Some(number) = number {
        return shortcut(
            slot.bg(ink.opacity(0.08))
                .border_1()
                .border_color(ink.opacity(0.15)),
            number,
            ink,
        );
    }
    if remote {
        slot.bg(vertical(rgb(0x43474b), rgb(0x202223)))
            .border_1()
            .border_color(ink.opacity(0.19))
            .child(Icon::Terminal.draw(rgb(0x99e5a2)).size(px(14.)))
    } else {
        let folder = readable_ink(surface, rgb(0xefbe83), rgb(0x88501d));
        slot.child(Icon::Folder.draw(folder).size(px(15.)))
    }
}

#[cfg(test)]
mod tests {
    use super::{ChromeColors, Label, Surface, label_badge_colors, luminance, track};
    use crate::theme::contrast;
    use gpui::rgb;

    #[test]
    fn selected_tab_and_focus_are_legible_in_light_dark_and_tinted_themes() {
        let dark = ChromeColors::new(None);
        let light = ChromeColors {
            panel: rgb(0xe9e9e8),
            selected: rgb(0xf8f8f6),
            selected_ink: rgb(0x303032),
            ink: rgb(0x232325),
            ..dark
        };
        for colors in [
            dark,
            light,
            ChromeColors {
                selected: rgb(0x5c60a4),
                ..dark
            },
            ChromeColors {
                selected: rgb(0x797979),
                ..light
            },
        ] {
            for label in std::iter::once(None).chain(Label::ALL.map(Some)) {
                let surface = Surface::new(colors, label);
                for stop in surface.face {
                    assert!(contrast(luminance(surface.ink), luminance(stop)) >= 4.5);
                }
                assert!(contrast(luminance(surface.focus), luminance(track(colors))) >= 4.5);
                assert!(luminance(surface.rim[0]) > luminance(surface.rim[1]));
                if let Some(label) = label {
                    for backdrop in [track(colors), surface.badge_backdrop()] {
                        let (fill, ink) = label_badge_colors(label, backdrop);
                        assert!(contrast(luminance(fill), luminance(ink)) >= 4.5);
                    }
                }
            }
        }
    }
}
