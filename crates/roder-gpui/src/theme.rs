use ratatui::style::Color;
pub const GROUND: u32 = 0x1a1917;
const ANSI: [u32; 16] = [
    0x181a20, 0xd96c78, 0x93be88, 0xe6bd78, 0x729ad3, 0xb189c9, 0x79bcba, 0xc4c8cf, 0x686f7b,
    0xff8793, 0xa8de98, 0xffd690, 0x9dbdf2, 0xd9a5ee, 0x9addda, 0xf3f5f7,
];

pub fn color(value: Color, default: u32) -> u32 {
    match value {
        Color::Reset => default,
        Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
        Color::Indexed(i @ 16..=231) => {
            let cube = [0, 95, 135, 175, 215, 255];
            let n = (i - 16) as usize;
            u32::from_be_bytes([0, cube[n / 36], cube[(n / 6) % 6], cube[n % 6]])
        }
        Color::Indexed(i @ 232..=255) => {
            let v = 8 + (i - 232) * 10;
            u32::from_be_bytes([0, v, v, v])
        }
        Color::Indexed(i) => ANSI[i as usize],
        c => {
            ANSI[match c {
                Color::Black => 0,
                Color::Red => 1,
                Color::Green => 2,
                Color::Yellow => 3,
                Color::Blue => 4,
                Color::Magenta => 5,
                Color::Cyan => 6,
                Color::Gray => 7,
                Color::DarkGray => 8,
                Color::LightRed => 9,
                Color::LightGreen => 10,
                Color::LightYellow => 11,
                Color::LightBlue => 12,
                Color::LightMagenta => 13,
                Color::LightCyan => 14,
                _ => 15,
            }]
        }
    }
}

pub(crate) fn luminance(color: gpui::Rgba) -> f32 {
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
}

pub(crate) fn contrast(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

// Retain the intended hue where possible. On mid-tone themes even the
// higher-contrast variant can need some white or black to stay legible.
pub(crate) fn readable_ink(
    background: gpui::Rgba,
    light: gpui::Rgba,
    dark: gpui::Rgba,
) -> gpui::Rgba {
    let surface = luminance(background);
    let (ink, target) = if contrast(surface, 0.) > contrast(surface, 1.) {
        (dark, gpui::rgb(0))
    } else {
        (light, gpui::rgb(0xffffff))
    };
    for step in 0..10 {
        let candidate = ink.blend(target.opacity(step as f32 * 0.1));
        if contrast(surface, luminance(candidate)) >= 4.5 {
            return candidate;
        }
    }
    target
}

fn ultra_color(background: gpui::Rgba) -> gpui::Rgba {
    readable_ink(background, gpui::rgb(0xb480ff), gpui::rgb(0x8138df))
}

#[derive(Clone, Copy)]
pub struct ChromeColors {
    pub panel: gpui::Rgba,
    pub border: gpui::Rgba,
    pub selected: gpui::Rgba,
    pub selected_ink: gpui::Rgba,
    pub ink: gpui::Rgba,
    pub muted: gpui::Rgba,
}
impl ChromeColors {
    pub fn new(frame: Option<&roder_tui::NativeViewState>) -> Self {
        if frame.is_none_or(|f| !f.custom_theme()) {
            return Self {
                panel: gpui::rgb(0x252422),
                border: gpui::rgb(0x403e3a),
                selected: gpui::rgb(0x343330),
                selected_ink: gpui::rgb(0xf4f3ef),
                ink: gpui::rgb(0xefeeeb),
                muted: gpui::rgb(0xaaa8a2),
            };
        }
        let resolve = |token: fn(&roder_tui::NativeViewState) -> Color, fallback| {
            gpui::rgb(frame.map_or(fallback, |f| color(token(f), fallback)))
        };
        let selected = resolve(|f| f.selection_bg, 0x303842);
        let selected_fallback = if luminance(selected) > 0.179 {
            0x101116
        } else {
            0xffffff
        };
        Self {
            panel: resolve(|f| f.dialog_bg, 0x20242b),
            border: resolve(|f| f.border, 0x363d45),
            selected,
            selected_ink: resolve(|f| f.selection_fg, selected_fallback),
            ink: resolve(|f| f.text, 0xdde2e8),
            muted: resolve(|f| f.muted, 0xb3bac5),
        }
    }

    pub(crate) fn composer_placeholder(self) -> gpui::Rgba {
        readable_ink(self.selected, self.muted, self.muted)
    }

    pub(crate) fn effort_color(self, effort: &str) -> gpui::Rgba {
        match effort {
            "ultra" => ultra_color(self.panel),
            _ => readable_ink(self.panel, gpui::rgb(0x58aaff), gpui::rgb(0x0054ad)),
        }
    }

    pub(crate) fn composer_effort_color(self, effort: &str, surface: gpui::Rgba) -> gpui::Rgba {
        match effort {
            "ultra" => ultra_color(surface),
            _ => readable_ink(surface, self.muted, self.muted),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ChromeColors, contrast, luminance};
    use gpui::rgb;

    #[test]
    fn high_contrast_placeholder_stays_readable_on_a_white_composer() {
        let colors = ChromeColors {
            selected: rgb(0xffffff),
            muted: rgb(0xffff00),
            ..ChromeColors::new(None)
        };
        assert!(
            contrast(
                luminance(colors.composer_placeholder()),
                luminance(colors.selected)
            ) >= 4.5
        );
    }

    #[test]
    fn effort_labels_follow_the_background_of_each_surface() {
        let colors = ChromeColors {
            panel: rgb(0xffff00),
            selected: rgb(0x0000ff),
            ..ChromeColors::new(None)
        };
        assert_eq!(colors.effort_color("max"), rgb(0x0054ad));
        assert_eq!(colors.effort_color("ultra"), rgb(0x8138df));
        let default = ChromeColors::new(None);
        assert_eq!(
            default.composer_effort_color("max", default.selected),
            default.muted
        );
        assert_eq!(default.effort_color("ultra"), rgb(0xb480ff));
    }

    #[test]
    fn effort_ink_retains_contrast_on_custom_themes() {
        for color in (0..=255)
            .map(|v| v * 0x010101)
            .chain([0x0000ff, 0xffff00, 0xff0000])
        {
            let colors = ChromeColors {
                panel: rgb(color),
                selected: rgb(color),
                ..ChromeColors::new(None)
            };
            for effort in ["max", "ultra"] {
                for ink in [
                    colors.composer_effort_color(effort, colors.selected),
                    colors.effort_color(effort),
                ] {
                    assert!(
                        contrast(luminance(ink), luminance(colors.panel)) >= 4.5,
                        "{color:06x} {effort} {ink:?}"
                    );
                }
            }
        }
    }
}
