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

fn light_background(color: gpui::Rgba) -> bool {
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b) > 0.179
}

fn ultra_color(background: gpui::Rgba) -> gpui::Rgba {
    gpui::rgb(if light_background(background) {
        0x8138df
    } else {
        0xb480ff
    })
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
        if frame.is_none_or(|f| !f.custom_theme) {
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
        let selected_fallback = if light_background(selected) {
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

    pub(crate) fn effort_color(self, effort: &str) -> gpui::Rgba {
        match effort {
            "ultra" => ultra_color(self.panel),
            _ if light_background(self.panel) => gpui::rgb(0x0054ad),
            _ => gpui::rgb(0x58aaff),
        }
    }

    pub(crate) fn composer_effort_color(self, effort: &str) -> gpui::Rgba {
        match effort {
            "ultra" => ultra_color(self.selected),
            _ => self.muted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ChromeColors;
    use gpui::rgb;

    #[test]
    fn effort_labels_follow_the_background_of_each_surface() {
        let colors = ChromeColors {
            panel: rgb(0xffff00),
            selected: rgb(0x0000ff),
            ..ChromeColors::new(None)
        };
        assert_eq!(colors.effort_color("max"), rgb(0x0054ad));
        assert_eq!(colors.composer_effort_color("max"), colors.muted);
        assert_eq!(colors.effort_color("ultra"), rgb(0x8138df));
        assert_eq!(colors.composer_effort_color("ultra"), rgb(0xb480ff));
    }
}
