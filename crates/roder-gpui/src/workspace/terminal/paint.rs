use super::{Terminal, engine::Size};
use alacritty_terminal::{
    term::{cell::Flags, color::Colors},
    vte::ansi::{Color, CursorShape, Rgb},
};
use gpui::*;

pub(super) const BACKGROUND: u32 = 0x191918;
const ANSI: [u32; 16] = [
    0x242424, 0xe97979, 0x86dba3, 0xe6c07b, 0x78adf5, 0xc69bf4, 0x77ced5, 0xd6d5d2, 0x888887,
    0xff9696, 0xa1efb5, 0xffda92, 0x9fc9ff, 0xe5b6ff, 0x99eef1, 0xffffff,
];

pub(super) fn palette(i: usize) -> Rgb {
    let value = match i {
        0..=15 => ANSI[i],
        16..=231 => {
            let n = i - 16;
            let component = |x: usize| [0, 95, 135, 175, 215, 255][x % 6];
            return Rgb {
                r: component(n / 36),
                g: component(n / 6),
                b: component(n),
            };
        }
        232..=255 => (8 + 10 * (i - 232) as u32) * 0x010101,
        257 => BACKGROUND,
        259..=266 => ANSI[i - 259],
        _ => 0xededea,
    };
    Rgb {
        r: (value >> 16) as u8,
        g: (value >> 8) as u8,
        b: value as u8,
    }
}

fn color(c: Color, colors: &Colors) -> Rgba {
    let index = |i: usize| colors[i].unwrap_or_else(|| palette(i));
    let Rgb { r, g, b } = match c {
        Color::Spec(c) => c,
        Color::Named(n) => index(n as usize),
        Color::Indexed(n) => index(n as usize),
    };
    rgb((r as u32) << 16 | (g as u32) << 8 | b as u32)
}

#[derive(PartialEq)]
struct Run {
    origin: Point<Pixels>,
    fg: Rgba,
    bg: Rgba,
    flags: Flags,
    text: String,
    columns: usize,
}

impl Run {
    fn draw(self, size: Size, font_size: f32, w: &mut Window, cx: &mut App) {
        let height = px(size.height as f32);
        let width = px(size.width as f32);
        if self.bg != rgb(BACKGROUND) {
            w.paint_quad(fill(
                Bounds::new(self.origin, gpui::size(width * self.columns as f32, height)),
                self.bg,
            ));
        }
        let flags = self.flags;
        let underline = flags.intersects(Flags::ALL_UNDERLINES);
        if self.text.trim().is_empty() && !underline && !flags.contains(Flags::STRIKEOUT) {
            return;
        }
        let mut font = font(crate::markdown::MONO);
        if flags.contains(Flags::BOLD) {
            font.weight = FontWeight::BOLD;
        }
        if flags.contains(Flags::ITALIC) {
            font.style = FontStyle::Italic;
        }
        let style = TextRun {
            len: self.text.len(),
            font,
            color: self.fg.into(),
            background_color: None,
            underline: underline.then_some(UnderlineStyle {
                thickness: px(1.),
                color: None,
                wavy: flags.contains(Flags::UNDERCURL),
            }),
            strikethrough: flags
                .contains(Flags::STRIKEOUT)
                .then_some(StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                }),
        };
        let force = self.text.is_ascii().then_some(width);
        let line = w
            .text_system()
            .shape_line(self.text.into(), px(font_size), &[style], force);
        let _ = line.paint(self.origin, height, TextAlign::Left, None, w, cx);
    }
}

impl Terminal {
    pub(super) fn paint(&mut self, bounds: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        self.bounds = bounds;
        let width = (self.font_size * 0.605).round().max(1.);
        let height = (self.font_size * 1.35).round();
        let size = Size {
            width: width as u16,
            height: height as u16,
            cols: (f32::from(bounds.size.width) / width).clamp(2., 2000.) as u16,
            rows: (f32::from(bounds.size.height) / height).clamp(1., 1000.) as u16,
        };
        self.session.resize(size);
        let focused = self.focus.is_focused(w) && w.is_window_active();
        let mut runs: Vec<Run> = Vec::new();
        let mut cursor = None;
        {
            // Snapshot styled runs before shaping: never hold the PTY lock
            // while asking the platform font system to resolve glyphs.
            let term = self.session.term.lock();
            let view = term.renderable_content();
            for cell in view.display_iter {
                let flags = cell.flags;
                if flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                let row = cell.point.line.0 + view.display_offset as i32;
                let origin = bounds.origin
                    + point(
                        px(cell.point.column.0 as f32 * width),
                        px(row as f32 * height),
                    );
                let mut fg = color(cell.fg, view.colors);
                let mut bg = color(cell.bg, view.colors);
                if flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if flags.contains(Flags::DIM) {
                    fg = bg.blend(fg.opacity(0.65));
                }
                if view.selection.is_some_and(|s| s.contains(cell.point)) {
                    bg = rgb(0x415778);
                    fg = rgb(0xffffff);
                }
                if cell.point == view.cursor.point
                    && view.cursor.shape != CursorShape::Hidden
                    && !self.exited
                {
                    let shape = if focused {
                        view.cursor.shape
                    } else {
                        CursorShape::HollowBlock
                    };
                    cursor = Some((origin, shape));
                    if shape == CursorShape::Block {
                        std::mem::swap(&mut fg, &mut bg);
                    }
                }
                let ch = if flags.contains(Flags::HIDDEN) || cell.c.is_control() {
                    ' '
                } else {
                    cell.c
                };
                let style = flags & (Flags::BOLD_ITALIC | Flags::ALL_UNDERLINES | Flags::STRIKEOUT);
                // ASCII spans share shaping work. Position other clusters
                // independently so fallback fonts never shift the grid.
                if ch.is_ascii()
                    && cell.zerowidth().is_none()
                    && let Some(last) = runs.last_mut()
                    && last.origin.y == origin.y
                    && last.fg == fg
                    && last.bg == bg
                    && last.flags == style
                    && last.text.is_ascii()
                    && last.origin.x + px(last.columns as f32 * width) == origin.x
                {
                    last.text.push(ch);
                    last.columns += 1;
                    continue;
                }
                let mut text = ch.to_string();
                if let Some(extra) = cell.zerowidth() {
                    text.extend(extra);
                }
                runs.push(Run {
                    origin,
                    fg,
                    bg,
                    flags: style,
                    text,
                    columns: if flags.contains(Flags::WIDE_CHAR) {
                        2
                    } else {
                        1
                    },
                });
            }
        }
        for run in runs {
            run.draw(size, self.font_size, w, cx);
        }
        if let Some((origin, shape)) = cursor {
            let ink = rgb(0xe6e6e4);
            let mut rect = Bounds::new(origin, gpui::size(px(width), px(height)));
            match shape {
                CursorShape::Beam => {
                    rect.size.width = px(2.);
                    w.paint_quad(fill(rect, ink));
                }
                CursorShape::Underline | CursorShape::HollowBlock => {
                    rect.origin.y += px(height - 2.);
                    rect.size.height = px(2.);
                    w.paint_quad(fill(rect, ink));
                }
                _ => (),
            }
            if !self.marked.is_empty() && self.find.is_none() {
                Run {
                    origin,
                    fg: ink,
                    bg: rgb(0x415778),
                    flags: Flags::UNDERLINE,
                    text: self.marked.clone(),
                    columns: self.marked.chars().count(),
                }
                .draw(size, self.font_size, w, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Rgb, palette};
    #[test]
    fn cube_and_grayscale_boundaries() {
        assert_eq!(palette(16), Rgb { r: 0, g: 0, b: 0 });
        assert_eq!(
            palette(231),
            Rgb {
                r: 255,
                g: 255,
                b: 255
            }
        );
        assert_eq!(palette(232).r, 8);
        assert_eq!(palette(255).g, 238);
    }
}
