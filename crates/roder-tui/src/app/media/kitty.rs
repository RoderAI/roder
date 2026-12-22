//! Kitty images placed with Unicode placeholders, which scroll and clip as ordinary cells.
//!
//! The placement names its size in cells (`c`, `r`), so the terminal scales the pixels. Without
//! that, a wrong or changed cell size leaves the image smaller than the space reserved for it.

use std::{
    num::NonZeroU16,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{
    DynamicImage,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use ratatui::{
    buffer::{Buffer, CellDiffOption},
    layout::{Rect, Size},
    style::Color,
};
use ratatui_image::sliced::SignedPosition;

const PLACEHOLDER: char = '\u{10EEEE}';
const CHUNK: usize = 4096;
/// The protocol's first row/column diacritics, enough for [`super::image::MAX_ROWS`].
const DIACRITICS: [char; 20] = [
    '\u{305}', '\u{30D}', '\u{30E}', '\u{310}', '\u{312}', '\u{33D}', '\u{33E}', '\u{33F}',
    '\u{346}', '\u{34A}', '\u{34B}', '\u{34C}', '\u{350}', '\u{351}', '\u{352}', '\u{357}',
    '\u{35B}', '\u{363}', '\u{364}', '\u{365}',
];
const _: () = assert!(DIACRITICS.len() == super::image::MAX_ROWS as usize);

/// The ID is carried by a 24-bit foreground color, so it must stay below 2^24.
static NEXT_ID: AtomicU32 = AtomicU32::new(0x52_4F00);

pub(super) struct KittyImage {
    id: u32,
    size: Size,
    tmux: bool,
    transmission: String,
    transmitted: AtomicBool,
}

impl KittyImage {
    pub fn new(image: &DynamicImage, size: Size, tmux: bool) -> image::ImageResult<Self> {
        let mut png = Vec::new();
        let encoder =
            PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive);
        // Video frames are RGB. Skip the conversion and the unused alpha channel.
        if let Some(rgb) = image.as_rgb8() {
            rgb.write_with_encoder(encoder)?;
        } else {
            image.to_rgba8().write_with_encoder(encoder)?;
        }
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed) & 0xFF_FFFF;
        Ok(Self {
            id,
            size,
            tmux,
            transmission: transmission(&png, id, size, tmux),
            transmitted: AtomicBool::new(false),
        })
    }

    /// Never issue a global delete that could remove another application's images.
    pub fn delete_command(&self) -> String {
        command(&format!("a=d,d=I,i={},q=2;", self.id), self.tmux)
    }

    pub fn render(&self, area: Rect, position: SignedPosition, buffer: &mut Buffer) {
        let [_, red, green, blue] = self.id.to_be_bytes();
        let x = area.x + position.x.max(0) as u16;
        let skipped = position.y.min(0).unsigned_abs();
        let top = area.y + position.y.max(0) as u16;
        let rows = (skipped..self.size.height).zip(top..area.bottom());
        for (image_row, y) in rows {
            for column in 0..self.size.width {
                let Some(cell) = buffer.cell_mut((x + column, y)) else {
                    continue;
                };
                let mut symbol = String::new();
                if !self.transmitted.swap(true, Ordering::Relaxed) {
                    symbol.push_str(&self.transmission);
                }
                symbol.push(PLACEHOLDER);
                // Cells to the right inherit the row and continue the column count.
                if column == 0 {
                    symbol.push(DIACRITICS[usize::from(image_row)]);
                    symbol.push(DIACRITICS[0]);
                }
                cell.set_symbol(&symbol)
                    .set_fg(Color::Rgb(red, green, blue))
                    .set_diff_option(CellDiffOption::ForcedWidth(NonZeroU16::MIN));
            }
        }
    }
}

fn transmission(png: &[u8], id: u32, size: Size, tmux: bool) -> String {
    let encoded = STANDARD.encode(png);
    let mut output = String::with_capacity(encoded.len() + encoded.len() / 64 + 128);
    let mut rest = encoded.as_str();
    let mut keys = format!(
        "q=2,i={id},a=T,U=1,f=100,t=d,c={},r={},",
        size.width, size.height
    );
    while !rest.is_empty() {
        let (chunk, remaining) = rest.split_at(rest.len().min(CHUNK));
        rest = remaining;
        let more = u8::from(!rest.is_empty());
        output.push_str(&command(&format!("{keys}m={more};{chunk}"), tmux));
        keys = "q=2,".into();
    }
    output
}

fn command(body: &str, tmux: bool) -> String {
    if tmux {
        format!("\x1bPtmux;\x1b\x1b_G{body}\x1b\x1b\\\x1b\\")
    } else {
        format!("\x1b_G{body}\x1b\\")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noisy_image() -> DynamicImage {
        let mut seed = 1u32;
        image::RgbaImage::from_fn(80, 80, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgba([
                (seed >> 8) as u8,
                (seed >> 16) as u8,
                (seed >> 24) as u8,
                255,
            ])
        })
        .into()
    }

    #[test]
    fn transmission_is_a_chunked_png_scaled_to_its_cells() {
        let source = noisy_image();
        let kitty = KittyImage::new(&source, Size::new(10, 5), false).unwrap();
        let mut payload = String::new();
        let commands: Vec<_> = kitty.transmission.split_terminator("\x1b\\").collect();
        assert!(commands.len() > 1);
        for (index, command) in commands.iter().enumerate() {
            let (keys, data) = command
                .strip_prefix("\x1b_G")
                .unwrap()
                .split_once(';')
                .unwrap();
            assert_eq!(keys.contains("a=T,U=1,f=100,t=d,c=10,r=5"), index == 0);
            assert_eq!(keys.ends_with("m=0"), index + 1 == commands.len());
            assert!(data.len() <= CHUNK);
            payload.push_str(data);
        }
        let png = STANDARD.decode(payload).unwrap();
        assert_eq!(
            image::load_from_memory(&png).unwrap().to_rgba8(),
            source.to_rgba8()
        );
    }

    #[test]
    fn clipped_rows_keep_their_image_position_and_transmit_once() {
        let kitty = KittyImage::new(&noisy_image(), Size::new(4, 6), false).unwrap();
        let area = Rect::new(1, 1, 8, 3);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 10, 6));
        kitty.render(area, SignedPosition::from((2, -2)), &mut buffer);
        let first = buffer[(3, 1)].symbol();
        assert!(first.starts_with("\x1b_G"));
        assert!(first.ends_with(&format!("{PLACEHOLDER}{}{}", DIACRITICS[2], DIACRITICS[0])));
        assert_eq!(
            buffer[(3, 3)].symbol(),
            format!("{PLACEHOLDER}{}{}", DIACRITICS[4], DIACRITICS[0])
        );
        assert_eq!(buffer[(4, 1)].symbol(), PLACEHOLDER.to_string());
        assert_eq!(buffer[(7, 1)].symbol(), " ");
        assert_eq!(
            buffer[(3, 4)].symbol(),
            " ",
            "must not paint below the area"
        );

        let mut next = Buffer::empty(buffer.area);
        kitty.render(area, SignedPosition::from((2, -2)), &mut next);
        assert!(
            next.content
                .iter()
                .all(|cell| !cell.symbol().contains('\x1b'))
        );
    }

    #[test]
    fn cleanup_targets_the_owned_id_and_wraps_for_tmux() {
        let mut kitty = KittyImage::new(&noisy_image(), Size::new(1, 1), false).unwrap();
        let id = kitty.id;
        assert_eq!(
            kitty.delete_command(),
            format!("\x1b_Ga=d,d=I,i={id},q=2;\x1b\\")
        );
        kitty.tmux = true;
        assert_eq!(
            kitty.delete_command(),
            format!("\x1bPtmux;\x1b\x1b_Ga=d,d=I,i={id},q=2;\x1b\x1b\\\x1b\\")
        );
    }
}
