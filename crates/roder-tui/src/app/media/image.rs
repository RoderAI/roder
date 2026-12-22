//! Bounded, local-only decoding and terminal protocol selection. Runs on the preview worker.

use std::{
    fs::File,
    io::{Cursor, IsTerminal, Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use image::{DynamicImage, ImageFormat, ImageReader};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Rect, Size},
    widgets::Widget,
};
use ratatui_image::{
    FontSize, Image,
    picker::ProtocolType,
    protocol::{Protocol, sixel::Sixel},
    sliced::SignedPosition,
};

use super::{kitty::KittyImage, video};

const MAX_INPUT_BYTES: u64 = 32 * 1024 * 1024;
const MAX_RASTER_BYTES: u64 = 64 * 1024 * 1024;
const MAX_DIMENSION: u32 = 16_384;
pub(super) const MAX_COLUMNS: u16 = 80;
pub(super) const MAX_ROWS: u16 = 20;
const MAX_PIXEL_WIDTH: u16 = 1280;
const MAX_PIXEL_HEIGHT: u16 = 640;

#[derive(Clone, Copy, Debug)]
pub(super) struct TerminalImages {
    pub protocol: ProtocolType,
    pub cell: FontSize,
    pub tmux: bool,
}

impl TerminalImages {
    /// Do not consume stdin: the event reader owns terminal responses. Unknown terminals,
    /// multiplexers without explicit opt-in, and Sixel without measured cells use labels.
    pub fn detect() -> Option<Self> {
        if !std::io::stdout().is_terminal() {
            return None;
        }
        Self::from_environment(
            &std::env::var("RODER_IMAGE_PROTOCOL").unwrap_or_default(),
            &std::env::var("TERM").unwrap_or_default(),
            &std::env::var("TERM_PROGRAM").unwrap_or_default(),
            std::env::var_os("TMUX").is_some(),
            measured_cell(),
        )
    }

    /// The size can be unknown at startup, and changes with the font size.
    pub fn remeasure(&mut self) {
        if let Some(cell) = measured_cell() {
            self.cell = cell;
        }
    }

    fn from_environment(
        requested: &str,
        term: &str,
        program: &str,
        tmux: bool,
        cell: Option<FontSize>,
    ) -> Option<Self> {
        let protocol = match requested {
            "none" | "off" => return None,
            "kitty" => ProtocolType::Kitty,
            "sixel" => ProtocolType::Sixel,
            "" | "auto" if !tmux => {
                // These terminals draw Unicode placeholders, which scroll and clip with the
                // text grid. Kitty graphics alone is not enough: WezTerm and Warp lack them.
                // TERM survives SSH; TERM_PROGRAM covers sessions that use a generic TERM.
                if matches!(term, "xterm-kitty" | "xterm-ghostty" | "xterm-rex")
                    || ["ghostty", "kitty", "rex"]
                        .iter()
                        .any(|name| program.eq_ignore_ascii_case(name))
                {
                    ProtocolType::Kitty
                } else if term.starts_with("foot") || term.contains("sixel") {
                    ProtocolType::Sixel
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        // Sixel paints physical pixels; guessing the cell size risks painting over the composer.
        let cell = match protocol {
            ProtocolType::Sixel => cell?,
            _ => cell.unwrap_or(FontSize::new(8, 16)),
        };
        Some(Self {
            protocol,
            cell,
            tmux,
        })
    }
}

fn measured_cell() -> Option<FontSize> {
    let size = crossterm::terminal::window_size().ok()?;
    let cell = FontSize::new(
        size.width.checked_div(size.columns)?,
        size.height.checked_div(size.rows)?,
    );
    (cell.width > 0 && cell.height > 0).then_some(cell)
}

enum EncodedImage {
    Kitty(KittyImage),
    // Encode exact cell-height strips on the worker. Generic Sixel band slicing rounds to
    // six-pixel bands and can overpaint a viewport clipped at both the top and the bottom.
    Sixel(Vec<Protocol>),
}

pub(super) struct LoadedImage {
    protocol: EncodedImage,
    pub size: Size,
    /// Length in seconds, when this is the poster of a video.
    pub duration: Option<f64>,
    rendered: AtomicBool,
}

impl LoadedImage {
    fn new(protocol: EncodedImage, size: Size, duration: Option<f64>) -> Self {
        Self {
            protocol,
            size,
            duration,
            rendered: AtomicBool::new(false),
        }
    }

    pub fn kitty(image: &DynamicImage, size: Size, tmux: bool) -> image::ImageResult<Self> {
        let kitty = KittyImage::new(image, size, tmux)?;
        Ok(Self::new(EncodedImage::Kitty(kitty), size, None))
    }

    pub fn is_sixel(&self) -> bool {
        matches!(self.protocol, EncodedImage::Sixel(_))
    }

    /// Hide owned Kitty placements outside drawing. Cached protocols must be rebuilt before
    /// reuse because the terminal data and the library's transmitted flag are now out of sync.
    pub fn suspend(&self) {
        let rendered = self.rendered.swap(false, Ordering::Relaxed);
        if !rendered || !std::io::stdout().is_terminal() {
            return;
        }
        if let EncodedImage::Kitty(kitty) = &self.protocol {
            let command = kitty.delete_command();
            let mut stdout = std::io::stdout().lock();
            let _ = stdout.write_all(command.as_bytes());
            let _ = stdout.flush();
        }
    }

    pub fn render(&self, frame: &mut Frame<'_>, area: Rect, position: SignedPosition) {
        self.rendered.store(true, Ordering::Relaxed);
        self.render_into(area, position, frame.buffer_mut());
    }

    fn render_into(&self, area: Rect, position: SignedPosition, buffer: &mut Buffer) {
        if self.size.width > area.width.saturating_sub(position.x.max(0) as u16) {
            return;
        }
        match &self.protocol {
            EncodedImage::Kitty(kitty) => kitty.render(area, position, buffer),
            EncodedImage::Sixel(rows) => {
                let skip = usize::from(position.y.unsigned_abs()) * usize::from(position.y < 0);
                let y = position.y.max(0) as u16;
                let available = usize::from(area.height.saturating_sub(y));
                for (row, protocol) in rows.iter().skip(skip).take(available).enumerate() {
                    let row_area = Rect::new(
                        area.x + position.x.max(0) as u16,
                        area.y + y + row as u16,
                        self.size.width,
                        1,
                    );
                    Image::new(protocol).render(row_area, buffer);
                }
            }
        }
    }
}

impl Drop for LoadedImage {
    fn drop(&mut self) {
        self.suspend();
    }
}

pub(super) fn load(
    path: &Path,
    width: u16,
    terminal: TerminalImages,
) -> Result<LoadedImage, String> {
    let (image, duration) = if video::is_playable(path) {
        video::poster(path)?
    } else {
        (decode(path)?, None)
    };
    let size = preview_size(image.width(), image.height(), width, terminal.cell)
        .ok_or_else(|| "not enough space".to_string())?;
    let image = image.resize_exact(
        u32::from(size.width) * u32::from(terminal.cell.width),
        u32::from(size.height) * u32::from(terminal.cell.height),
        image::imageops::FilterType::Triangle,
    );
    let protocol = if terminal.protocol == ProtocolType::Kitty {
        let kitty = KittyImage::new(&image, size, terminal.tmux)
            .map_err(|_| "terminal encoding failed".to_string())?;
        EncodedImage::Kitty(kitty)
    } else {
        let mut rows = Vec::with_capacity(usize::from(size.height));
        for row in 0..size.height {
            let strip = image.crop_imm(
                0,
                u32::from(row) * u32::from(terminal.cell.height),
                image.width(),
                u32::from(terminal.cell.height),
            );
            let sixel = Sixel::new(strip, Size::new(size.width, 1), terminal.tmux)
                .map_err(|_| "terminal encoding failed".to_string())?;
            rows.push(Protocol::Sixel(sixel));
        }
        EncodedImage::Sixel(rows)
    };
    Ok(LoadedImage::new(protocol, size, duration))
}

pub(super) fn preview_size(width: u32, height: u32, columns: u16, cell: FontSize) -> Option<Size> {
    if cell.width == 0 || cell.height == 0 {
        return None;
    }
    let columns = columns
        .saturating_sub(2)
        .min(MAX_COLUMNS)
        .min(MAX_PIXEL_WIDTH / cell.width);
    let max_rows = MAX_ROWS.min(MAX_PIXEL_HEIGHT / cell.height);
    if width == 0 || height == 0 || columns == 0 || max_rows == 0 {
        return None;
    }
    let scale = (f64::from(columns) * f64::from(cell.width) / f64::from(width))
        .min(f64::from(max_rows) * f64::from(cell.height) / f64::from(height))
        .min(1.0);
    let cols = (f64::from(width) * scale / f64::from(cell.width)).ceil() as u16;
    let rows = (f64::from(height) * scale / f64::from(cell.height)).ceil() as u16;
    Some(Size::new(cols.clamp(1, columns), rows.clamp(1, max_rows)))
}

pub(in crate::app) fn decode(path: &Path) -> Result<DynamicImage, String> {
    let metadata = path.metadata().map_err(|_| "file unavailable")?;
    if !metadata.is_file() {
        return Err("not a regular file".into());
    }
    if metadata.len() > MAX_INPUT_BYTES {
        return Err("image exceeds 32 MiB".into());
    }
    let file = File::open(path).map_err(|_| "file unavailable")?;
    let mut bytes = Vec::new();
    file.take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "image read failed")?;
    if bytes.len() as u64 > MAX_INPUT_BYTES {
        return Err("image exceeds 32 MiB".into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_RASTER_BYTES);
    let mut reader = ImageReader::new(Cursor::new(bytes.as_slice()))
        .with_guessed_format()
        .map_err(|_| "unrecognized image")?;
    reader.limits(limits.clone());
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    ) {
        return Err("preview supports PNG, JPEG and WebP".into());
    }
    let format = reader.format().ok_or("unrecognized image")?;
    let (width, height) = reader
        .into_dimensions()
        .map_err(|_| "invalid or oversized image")?;
    if width > MAX_DIMENSION
        || height > MAX_DIMENSION
        || u64::from(width) * u64::from(height) * 4 > MAX_RASTER_BYTES
    {
        return Err("invalid or oversized image".into());
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|_| "invalid or oversized image".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_and_tmux_terminals_use_metadata_without_explicit_opt_in() {
        assert!(TerminalImages::from_environment("", "xterm", "", false, None).is_none());
        assert!(TerminalImages::from_environment("", "xterm-kitty", "", true, None).is_none());
        assert!(TerminalImages::from_environment("none", "xterm-kitty", "", false, None).is_none());
        assert!(TerminalImages::from_environment("kitty", "screen", "", true, None).is_some());
    }

    #[test]
    fn placeholder_terminals_are_detected_by_program_or_term() {
        for (term, program) in [
            ("xterm-256color", "rex"),
            ("xterm-256color", "ghostty"),
            ("xterm-rex", ""),
            ("xterm-ghostty", ""),
            ("xterm-kitty", ""),
        ] {
            let found = TerminalImages::from_environment("", term, program, false, None);
            assert_eq!(
                found.map(|terminal| terminal.protocol),
                Some(ProtocolType::Kitty),
                "{term} {program}"
            );
        }
        for program in ["WezTerm", "WarpTerminal", "Apple_Terminal", "vscode"] {
            assert!(
                TerminalImages::from_environment("", "xterm-256color", program, false, None)
                    .is_none()
            );
        }
    }

    #[test]
    fn sixel_requires_measured_cell_size_and_kitty_does_not() {
        assert!(TerminalImages::from_environment("", "foot", "", false, None).is_none());
        assert!(TerminalImages::from_environment("", "xterm-kitty", "", false, None).is_some());
        assert!(
            TerminalImages::from_environment("", "foot", "", false, Some(FontSize::new(8, 16)))
                .is_some()
        );
    }

    #[test]
    fn preview_dimensions_fit_both_axes_and_reflow_on_resize() {
        let cell = FontSize::new(8, 16);
        assert_eq!(preview_size(1024, 1024, 80, cell), Some(Size::new(40, 20)));
        assert_eq!(preview_size(1024, 1024, 18, cell), Some(Size::new(16, 8)));
        assert_eq!(preview_size(2, 2, 0, cell), None);
        assert_eq!(preview_size(1, 16000, 80, cell), Some(Size::new(1, 20)));
    }

    #[test]
    fn decoder_rejects_corruption_and_oversized_input_before_allocation() {
        let path = std::env::temp_dir().join(format!("roder-preview-{}.png", std::process::id()));
        std::fs::write(&path, b"not a PNG").unwrap();
        assert!(decode(&path).is_err());
        let file = File::create(&path).unwrap();
        file.set_len(MAX_INPUT_BYTES + 1).unwrap();
        assert_eq!(decode(&path).unwrap_err(), "image exceeds 32 MiB");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn actual_kitty_pixels_are_encoded_into_the_render_buffer() {
        use ratatui::{buffer::Buffer, layout::Rect};

        let path =
            std::env::temp_dir().join(format!("roder-preview-pixels-{}.png", std::process::id()));
        image::RgbaImage::from_pixel(8, 16, image::Rgba([30, 40, 50, 255]))
            .save(&path)
            .unwrap();
        let terminal = TerminalImages {
            protocol: ProtocolType::Kitty,
            cell: FontSize::new(8, 16),
            tmux: false,
        };
        let loaded = load(&path, 20, terminal).unwrap();
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, 5));
        loaded.render_into(buffer.area, SignedPosition::from((2, 1)), &mut buffer);
        let encoded = buffer
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(encoded.contains("\x1b_Gq=2,"));
        assert_eq!(loaded.size, Size::new(1, 1));
        // A buffer-only test has not transmitted pixels to the real terminal.
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn decoder_rejects_an_excessive_declared_raster() {
        use image::ImageEncoder;
        let path = std::env::temp_dir().join(format!(
            "roder-preview-dimensions-{}.png",
            std::process::id()
        ));
        let file = File::create(&path).unwrap();
        image::codecs::png::PngEncoder::new(file)
            .write_image(
                &vec![0; (MAX_DIMENSION as usize + 1) * 4],
                MAX_DIMENSION + 1,
                1,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        assert_eq!(decode(&path).unwrap_err(), "invalid or oversized image");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn actual_sixel_pixels_are_encoded_into_the_render_buffer() {
        use ratatui::{buffer::Buffer, layout::Rect};

        let path =
            std::env::temp_dir().join(format!("roder-preview-sixel-{}.png", std::process::id()));
        image::RgbaImage::from_pixel(8, 16, image::Rgba([30, 40, 50, 255]))
            .save(&path)
            .unwrap();
        let loaded = load(
            &path,
            20,
            TerminalImages {
                protocol: ProtocolType::Sixel,
                cell: FontSize::new(8, 16),
                tmux: false,
            },
        )
        .unwrap();
        assert!(matches!(loaded.protocol, EncodedImage::Sixel(_)));
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, 5));
        loaded.render_into(buffer.area, SignedPosition::from((2, 1)), &mut buffer);
        let encoded = buffer
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(encoded.contains("\x1bP"));
        assert!(encoded.contains('q'));
        std::fs::remove_file(path).unwrap();
    }
}
