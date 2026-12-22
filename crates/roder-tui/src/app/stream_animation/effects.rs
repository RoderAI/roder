//! How a newly streamed character looks until it settles.
//!
//! Effects recolor cells that are already painted, and may swap in another one-column glyph. They
//! never move text, and a settled cell keeps exactly the style the transcript gave it.

use ratatui::{buffer::Cell, style::Color};

use super::super::Theme;

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
pub(in crate::app) enum StreamAnimation {
    #[default]
    Ember,
    Silk,
    Decrypt,
    Stardust,
    Off,
}

impl StreamAnimation {
    pub(in crate::app) const ALL: [Self; 5] = [
        Self::Ember,
        Self::Silk,
        Self::Decrypt,
        Self::Stardust,
        Self::Off,
    ];

    pub(in crate::app) fn id(self) -> &'static str {
        match self {
            Self::Ember => "ember",
            Self::Silk => "silk",
            Self::Decrypt => "decrypt",
            Self::Stardust => "stardust",
            Self::Off => "off",
        }
    }

    pub(in crate::app) fn label(self) -> &'static str {
        match self {
            Self::Ember => "Ember",
            Self::Silk => "Silk",
            Self::Decrypt => "Decrypt",
            Self::Stardust => "Stardust",
            Self::Off => "Off",
        }
    }

    pub(in crate::app) fn about(self) -> &'static str {
        match self {
            Self::Ember => "lands white-hot, then cools",
            Self::Silk => "soft fade with a lavender sheen",
            Self::Decrypt => "cipher characters lock into place",
            Self::Stardust => "twinkling dots gather into letters",
            Self::Off => "plain text",
        }
    }

    /// Unknown names fall back to the default.
    pub(in crate::app) fn from_config(name: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|animation| Some(animation.id()) == name)
            .unwrap_or_default()
    }

    /// Seconds until a character looks like ordinary text.
    pub(super) fn settle_time(self) -> f32 {
        match self {
            Self::Ember => 2.4,
            Self::Silk => 3.0,
            Self::Decrypt => 1.3,
            Self::Stardust => 3.1,
            Self::Off => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rgb(f32, f32, f32);

const WHITE: Rgb = Rgb(255., 255., 255.);

/// Where and when a character appeared.
#[derive(Clone, Copy)]
pub(super) struct Glyph {
    /// Position in the message, which stays the same while the transcript scrolls.
    pub index: usize,
    pub column: u16,
    pub row: usize,
    /// Seconds since this character appeared.
    pub age: f32,
    /// Seconds since the message started.
    pub time: f32,
}

pub(super) struct Shader {
    animation: StreamAnimation,
    dark: bool,
    true_color: bool,
    text: Rgb,
    background: Rgb,
    width: f32,
}

impl Shader {
    pub(super) fn new(animation: StreamAnimation, theme: Theme, width: u16) -> Self {
        let themed = theme.body_background.and_then(rgb);
        let dark = themed.map_or(theme.dark, |color| luminance(color) < 128.0);
        // The terminal's own colors are unknown, so fades aim for typical ones.
        let (text, background) = if dark {
            (Rgb(230., 232., 238.), Rgb(30., 32., 38.))
        } else {
            (Rgb(34., 36., 44.), Rgb(250., 250., 252.))
        };
        Self {
            animation,
            dark,
            true_color: theme.true_color,
            text,
            background: themed.unwrap_or(background),
            width: width.into(),
        }
    }

    pub(super) fn shade(&self, cell: &mut Cell, glyph: Glyph) {
        let Glyph {
            index, age, time, ..
        } = glyph;
        if age >= self.animation.settle_time() {
            return;
        }
        let base = rgb(cell.fg).unwrap_or(self.text);
        let background = rgb(cell.bg).unwrap_or(self.background);
        let tone = |color| self.tone(color);
        let color = match self.animation {
            StreamAnimation::Off => return,
            StreamAnimation::Ember => {
                const HEAT: [Rgb; 5] = [
                    Rgb(255., 252., 226.),
                    Rgb(255., 220., 110.),
                    Rgb(255., 152., 56.),
                    Rgb(238., 88., 58.),
                    Rgb(178., 66., 78.),
                ];
                let flicker =
                    (hash(index, slot(time, 16.0)) - 0.5) * 0.22 * (1.0 - ease(0.8, 1.4, age));
                let heat = tone(ramp(&HEAT, (age / 1.35).powf(0.75) + flicker));
                self.glow(cell, age);
                mix(heat, base, ease(1.25, 2.4, age))
            }
            StreamAnimation::Silk => {
                // New text rests slightly dim, which gives the sheen something to lift.
                let fresh = 1.0 - ease(1.3, 3.0, age);
                let rest = mix(base, background, 0.42 * fresh);
                let shown = mix(mix(background, base, 0.15), rest, ease(0.0, 0.4, age));
                let path = f32::from(glyph.column) + glyph.row as f32 * 5.0 - time * 62.0;
                let distance = path.rem_euclid(self.width + 46.0) - 23.0;
                let glow = bump(distance, 11.0) * 0.95 * fresh;
                let lit = mix(shown, tone(Rgb(186., 148., 255.)), glow);
                mix(lit, tone(WHITE), bump(distance - 1.0, 3.4) * fresh)
            }
            StreamAnimation::Decrypt => {
                let locks = 0.06 + hash(index, 5) * 0.4;
                if age < locks && single_width(cell.symbol()) {
                    cell.set_char(cipher(index, time));
                    let shimmer = hash(index, slot(time, 20.0));
                    tone(mix(Rgb(30., 130., 140.), Rgb(80., 230., 200.), shimmer))
                } else {
                    let since = age - locks;
                    let flash = mix(
                        tone(WHITE),
                        tone(Rgb(110., 245., 225.)),
                        ease(0.0, 0.14, since),
                    );
                    mix(flash, base, ease(0.12, 0.8, since))
                }
            }
            StreamAnimation::Stardust => {
                let star = tone(star(index));
                let gathers = 0.1 + hash(index, 9) * 0.34;
                if age < gathers && single_width(cell.symbol()) {
                    let step = (age / gathers * 5.0) as usize;
                    cell.set_char(['⠂', '⠢', '⠪', '⠶', '⠿'][step.min(4)]);
                    let twinkle = 0.45 + 0.55 * hash(index, slot(time, 14.0));
                    mix(background, star, twinkle)
                } else {
                    let since = age - gathers;
                    let lit = mix(tone(WHITE), star, ease(0.0, 0.25, since));
                    let settled = mix(lit, base, ease(0.3, 1.3, since));
                    // A few letters twinkle once more before they settle.
                    if hash(index, 12) > 0.84 {
                        let again = 1.2 + hash(index, 11) * 1.4;
                        mix(settled, star, bump(age - again, 0.16))
                    } else if since >= 1.3 {
                        return;
                    } else {
                        settled
                    }
                }
            }
        };
        cell.fg = self.color(color);
    }

    /// Ember's warm background. The painter also uses it for the space between two words.
    pub(super) fn glow(&self, cell: &mut Cell, age: f32) {
        if self.animation != StreamAnimation::Ember || !self.true_color {
            return;
        }
        // Stop while the tint is still warm. Its last steps would show as gray boxes on
        // terminals whose real background differs from the assumed one.
        let strength = 0.24 * (1.0 - ease(0.0, 0.45, age));
        if strength > 0.08 {
            let background = rgb(cell.bg).unwrap_or(self.background);
            cell.bg = self.color(mix(background, Rgb(255., 120., 40.), strength));
        }
    }

    /// Columns after the newest character that may hold a spark.
    pub(super) fn reach(&self) -> u16 {
        match self.animation {
            StreamAnimation::Ember => 7,
            StreamAnimation::Decrypt => 9,
            StreamAnimation::Stardust => 16,
            StreamAnimation::Silk | StreamAnimation::Off => 0,
        }
    }

    /// Decorate an empty cell `distance` columns after the newest character, `head`.
    pub(super) fn spark(&self, cell: &mut Cell, head: Glyph, distance: u16) {
        let index = head.index + usize::from(distance);
        let near = f32::from(distance) / f32::from(self.reach() + 1);
        let strength = (1.0 - ease(0.15, 0.6, head.age)) * (1.0 - near);
        let roll = hash(index, slot(head.time, 18.0));
        let pick = (roll * 100.0) as usize;
        let (chance, glyph, color) = match self.animation {
            StreamAnimation::Ember => (
                0.4,
                ['·', '.', '\'', '·'][pick % 4],
                mix(Rgb(255., 220., 120.), Rgb(240., 90., 50.), near),
            ),
            StreamAnimation::Decrypt => (1.0, cipher(index, head.time), Rgb(40., 160., 160.)),
            StreamAnimation::Stardust => (
                0.3,
                ['⠁', '⠂', '⠄', '⠐', '⠠'][pick % 5],
                star(index + slot(head.time, 5.0)),
            ),
            StreamAnimation::Silk | StreamAnimation::Off => return,
        };
        if roll > chance || strength < 0.05 {
            return;
        }
        let background = rgb(cell.bg).unwrap_or(self.background);
        cell.set_char(glyph);
        cell.fg = self.color(mix(background, self.tone(color), strength));
    }

    /// Effect colors are picked for dark backgrounds. On light ones, darken them until they read.
    fn tone(&self, color: Rgb) -> Rgb {
        if self.dark {
            return color;
        }
        let k = (118.0 / luminance(color).max(1.0)).min(1.0);
        Rgb(color.0 * k, color.1 * k, color.2 * k)
    }

    fn color(&self, Rgb(r, g, b): Rgb) -> Color {
        if self.true_color {
            // Coarser steps look the same, and cells that barely changed are not sent again.
            let step = |value: f32| ((value / 8.0).round() * 8.0) as u8;
            Color::Rgb(step(r), step(g), step(b))
        } else {
            let level = |value: f32| match value {
                v if v < 48.0 => 0,
                v if v < 115.0 => 1,
                v => ((v - 35.0) / 40.0) as u8,
            };
            Color::Indexed(16 + 36 * level(r) + 6 * level(g) + level(b))
        }
    }
}

/// The color a terminal shows, or `None` for its default.
fn rgb(color: Color) -> Option<Rgb> {
    let index = match color {
        Color::Rgb(r, g, b) => return Some(Rgb(r.into(), g.into(), b.into())),
        Color::Indexed(index) => index,
        Color::Reset => return None,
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
        Color::White => 15,
    };
    Some(match index {
        // Terminals choose these 16 themselves, so these are typical values.
        0..=15 => {
            let (on, off) = if index < 8 { (190., 0.) } else { (255., 90.) };
            let channel = |bit: u8| if index & bit == 0 { off } else { on };
            match index {
                7 => Rgb(200., 200., 200.),
                8 => Rgb(118., 118., 118.),
                _ => Rgb(channel(1), channel(2), channel(4)),
            }
        }
        16..=231 => {
            let level = |value: u8| match value % 6 {
                0 => 0.0,
                n => 55.0 + 40.0 * f32::from(n),
            };
            let index = index - 16;
            Rgb(level(index / 36), level(index / 6), level(index))
        }
        232.. => {
            let gray = 8.0 + 10.0 * f32::from(index - 232);
            Rgb(gray, gray, gray)
        }
    })
}

fn luminance(Rgb(r, g, b): Rgb) -> f32 {
    0.3 * r + 0.59 * g + 0.11 * b
}

fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    let k = k.clamp(0.0, 1.0);
    Rgb(
        a.0 + (b.0 - a.0) * k,
        a.1 + (b.1 - a.1) * k,
        a.2 + (b.2 - a.2) * k,
    )
}

/// 0 before `from`, 1 after `to`, eased in between.
fn ease(from: f32, to: f32, value: f32) -> f32 {
    let k = ((value - from) / (to - from)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

fn bump(distance: f32, width: f32) -> f32 {
    (-(distance / width).powi(2)).exp()
}

/// Walk through evenly spaced colors, `k` in 0..=1.
fn ramp(stops: &[Rgb], k: f32) -> Rgb {
    let at = k.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (at as usize).min(stops.len() - 2);
    mix(stops[i], stops[i + 1], at - i as f32)
}

/// Repeatable noise in 0..1.
fn hash(a: usize, b: usize) -> f32 {
    let mut x = (a as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (b as u64 + 7).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    (x % 10_000) as f32 / 10_000.0
}

/// Noise that changes `rate` times a second.
fn slot(time: f32, rate: f32) -> usize {
    (time * rate) as usize
}

fn cipher(index: usize, time: f32) -> char {
    const SET: &[u8] = b"01<>/\\|=+*#%&$?{}[]XZKNVA7391";
    SET[(hash(index, slot(time, 22.0)) * SET.len() as f32) as usize] as char
}

fn star(index: usize) -> Rgb {
    const STARS: [Rgb; 5] = [
        Rgb(255., 186., 222.),
        Rgb(178., 206., 255.),
        Rgb(255., 232., 178.),
        Rgb(208., 186., 255.),
        Rgb(180., 246., 232.),
    ];
    STARS[(hash(index, 21) * 5.0) as usize]
}

/// Swapping a glyph for one of another width would shift the rest of the line.
fn single_width(symbol: &str) -> bool {
    symbol.len() == 1 || ratatui::text::Span::raw(symbol).width() == 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{style::Style, text::Span};

    fn glyph(index: usize, age: f32) -> Glyph {
        Glyph {
            index,
            column: (index % 80) as u16,
            row: index / 80,
            age,
            time: index as f32 / 130.0 + age,
        }
    }

    fn shaders() -> impl Iterator<Item = Shader> {
        StreamAnimation::ALL.into_iter().flat_map(|animation| {
            [(true, true), (true, false), (false, true), (false, false)].map(|(dark, depth)| {
                let mut theme = Theme::for_dark_background(dark);
                theme.true_color = depth;
                Shader::new(animation, theme, 80)
            })
        })
    }

    #[test]
    fn settled_text_keeps_exactly_its_own_style() {
        for shader in shaders() {
            for style in [Style::new(), Style::new().fg(Color::Indexed(212)).bold()] {
                let mut cell = Cell::new("x");
                cell.set_style(style);
                let before = cell.clone();
                shader.shade(&mut cell, glyph(3, shader.animation.settle_time()));
                assert_eq!(cell, before, "{:?}", shader.animation);
            }
        }
    }

    #[test]
    fn no_frame_changes_how_many_columns_a_glyph_takes() {
        for shader in shaders() {
            for frame in 0..110 {
                for index in 0..60 {
                    for symbol in ["x", "é", "狐", "🦊"] {
                        let mut cell = Cell::new(symbol);
                        shader.shade(&mut cell, glyph(index, frame as f32 / 30.0));
                        let width = |symbol| Span::raw(symbol).width();
                        assert_eq!(width(cell.symbol()), width(symbol));
                    }
                    for distance in 1..=shader.reach() {
                        let mut cell = Cell::new(" ");
                        shader.spark(&mut cell, glyph(index, frame as f32 / 30.0), distance);
                        assert_eq!(Span::raw(cell.symbol()).width(), 1);
                    }
                }
            }
        }
    }

    #[test]
    fn terminals_without_true_color_get_palette_colors_and_no_tint() {
        let mut theme = Theme::for_dark_background(true);
        theme.true_color = false;
        for animation in StreamAnimation::ALL {
            let mut cell = Cell::new("x");
            Shader::new(animation, theme, 80).shade(&mut cell, glyph(1, 0.05));
            assert!(!matches!(cell.fg, Color::Rgb(..)), "{animation:?}");
            assert_eq!(cell.bg, Color::Reset);
        }
    }

    #[test]
    fn palette_colors_survive_a_round_trip() {
        let mut theme = Theme::for_dark_background(true);
        theme.true_color = false;
        let shader = Shader::new(StreamAnimation::Ember, theme, 80);
        for index in 16..=231 {
            let color = rgb(Color::Indexed(index)).unwrap();
            assert_eq!(shader.color(color), Color::Indexed(index));
        }
    }

    #[test]
    fn unknown_names_use_the_default() {
        for animation in StreamAnimation::ALL {
            assert_eq!(
                StreamAnimation::from_config(Some(animation.id())),
                animation
            );
        }
        assert_eq!(
            StreamAnimation::from_config(Some("lava")),
            StreamAnimation::Ember
        );
        assert_eq!(StreamAnimation::from_config(None), StreamAnimation::Ember);
    }
}
