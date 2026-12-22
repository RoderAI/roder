//! Estimates what an image costs in prompt tokens from its pixel size.
//!
//! Vision models bill by area, not by file size: an icon costs a few tokens
//! and a full screenshot several thousand. The size is read from the header of
//! an inline image, decoding only the few base64 characters that hold it.

use base64::Engine;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};

/// Used when the size is unknown: a remote URL or an unrecognized header.
pub(crate) const UNKNOWN_IMAGE_TOKENS: u32 = 1_600;

/// Claude's patch size. OpenAI's is 32, so this errs slightly high there.
const PATCH_PIXELS: u32 = 28;
/// Providers shrink larger images first; this is Claude's high-resolution cap.
const MAX_IMAGE_TOKENS: u32 = 4_784;
/// OpenAI's cap for images sent with `detail: "original"`.
const MAX_ORIGINAL_DETAIL_TOKENS: u32 = 10_000;
const MAX_JPEG_SEGMENTS: usize = 1_024;

const BASE64: GeneralPurpose = GeneralPurpose::new(
    &base64::alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

pub(crate) fn image_tokens(image_url: &str, detail: Option<&str>) -> u32 {
    let Some((width, height)) = inline_image_size(image_url) else {
        return UNKNOWN_IMAGE_TOKENS;
    };
    let cap = if detail == Some("original") {
        MAX_ORIGINAL_DETAIL_TOKENS
    } else {
        MAX_IMAGE_TOKENS
    };
    width
        .div_ceil(PATCH_PIXELS)
        .saturating_mul(height.div_ceil(PATCH_PIXELS))
        .min(cap)
}

fn inline_image_size(image_url: &str) -> Option<(u32, u32)> {
    let (media_type, data) = image_url.strip_prefix("data:")?.split_once(',')?;
    if !media_type.ends_with(";base64") {
        return None;
    }
    let bytes = Base64Bytes(data.as_bytes());
    let (width, height) = png_size(&bytes)
        .or_else(|| gif_size(&bytes))
        .or_else(|| webp_size(&bytes))
        .or_else(|| jpeg_size(&bytes))?;
    (width > 0 && height > 0).then_some((width, height))
}

/// Random access to base64 data without decoding all of it.
struct Base64Bytes<'a>(&'a [u8]);

impl Base64Bytes<'_> {
    fn read<const N: usize>(&self, offset: usize) -> Option<[u8; N]> {
        let start = (offset / 3).checked_mul(4)?;
        let end = offset
            .checked_add(N)?
            .div_ceil(3)
            .checked_mul(4)?
            .min(self.0.len());
        let decoded = BASE64.decode(self.0.get(start..end)?).ok()?;
        let skip = offset % 3;
        decoded.get(skip..skip + N)?.try_into().ok()
    }
}

fn png_size(bytes: &Base64Bytes) -> Option<(u32, u32)> {
    let header = bytes.read::<24>(0)?;
    if !header.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let field = |at: usize| u32::from_be_bytes([0, 1, 2, 3].map(|n| header[at + n]));
    Some((field(16), field(20)))
}

fn gif_size(bytes: &Base64Bytes) -> Option<(u32, u32)> {
    let header = bytes.read::<10>(0)?;
    if !header.starts_with(b"GIF8") {
        return None;
    }
    let field = |at: usize| u32::from(u16::from_le_bytes([header[at], header[at + 1]]));
    Some((field(6), field(8)))
}

fn webp_size(bytes: &Base64Bytes) -> Option<(u32, u32)> {
    let header = bytes.read::<30>(0)?;
    if !header.starts_with(b"RIFF") || &header[8..12] != b"WEBP" {
        return None;
    }
    let at = |n: usize| u32::from(header[n]);
    match &header[12..16] {
        b"VP8 " => Some((
            (at(26) | at(27) << 8) & 0x3fff,
            (at(28) | at(29) << 8) & 0x3fff,
        )),
        b"VP8L" => {
            let packed = at(21) | at(22) << 8 | at(23) << 16 | at(24) << 24;
            Some(((packed & 0x3fff) + 1, (packed >> 14 & 0x3fff) + 1))
        }
        b"VP8X" => Some((
            (at(24) | at(25) << 8 | at(26) << 16) + 1,
            (at(27) | at(28) << 8 | at(29) << 16) + 1,
        )),
        _ => None,
    }
}

/// Walks the segments before the frame header, which can follow large EXIF and
/// color-profile blocks.
fn jpeg_size(bytes: &Base64Bytes) -> Option<(u32, u32)> {
    if bytes.read::<2>(0)? != [0xff, 0xd8] {
        return None;
    }
    let mut offset = 2usize;
    for _ in 0..MAX_JPEG_SEGMENTS {
        let [prefix, marker] = bytes.read::<2>(offset)?;
        if prefix != 0xff {
            return None;
        }
        match marker {
            // A fill byte before the real marker.
            0xff => offset += 1,
            // Markers without a length.
            0x01 | 0xd0..=0xd7 => offset += 2,
            // Start of frame, excluding the three unrelated markers in range.
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                let [h1, h2, w1, w2] = bytes.read::<4>(offset + 5)?;
                return Some((
                    u32::from(u16::from_be_bytes([w1, w2])),
                    u32::from(u16::from_be_bytes([h1, h2])),
                ));
            }
            // Pixel data begins or the image ends without a frame header.
            0xda | 0xd9 => return None,
            _ => {
                let length = u16::from_be_bytes(bytes.read::<2>(offset + 2)?);
                offset = offset.checked_add(2 + usize::from(length))?;
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(bytes: &[u8]) -> String {
        format!("data:image/any;base64,{}", BASE64.encode(bytes))
    }

    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend([8, 6, 0, 0, 0]);
        bytes
    }

    #[test]
    fn cost_follows_the_image_size_up_to_a_cap() {
        for (width, height, expected) in [
            (16, 16, 1),
            (200, 200, 64),
            (1_000, 1_000, 1_296),
            (1_920, 1_080, 2_691),
            (3_840, 2_160, MAX_IMAGE_TOKENS),
            (u32::MAX, u32::MAX, MAX_IMAGE_TOKENS),
        ] {
            assert_eq!(image_tokens(&url(&png(width, height)), None), expected);
        }
        let large = url(&png(3_840, 2_160));
        assert_eq!(image_tokens(&large, Some("high")), MAX_IMAGE_TOKENS);
        assert_eq!(image_tokens(&large, Some("original")), 10_000);
    }

    #[test]
    fn reads_every_supported_header() {
        let mut gif = b"GIF89a".to_vec();
        gif.extend([0x40, 0x01, 0xf0, 0x00]);
        assert_eq!(inline_image_size(&url(&gif)), Some((320, 240)));

        let webp = |kind: &[u8; 4], tail: [u8; 14]| {
            let mut bytes = b"RIFF\0\0\0\0WEBP".to_vec();
            bytes.extend(kind);
            bytes.extend(tail);
            url(&bytes)
        };
        let lossy = [
            0, 0, 0, 0, 0, 0, 0, 0x9d, 0x01, 0x2a, 0x40, 0x01, 0xf0, 0x00,
        ];
        assert_eq!(inline_image_size(&webp(b"VP8 ", lossy)), Some((320, 240)));
        let packed = (319u32 | 239 << 14).to_le_bytes();
        let mut lossless = [0u8; 14];
        lossless[4] = 0x2f;
        lossless[5..9].copy_from_slice(&packed);
        assert_eq!(
            inline_image_size(&webp(b"VP8L", lossless)),
            Some((320, 240))
        );
        let extended = [0, 0, 0, 0, 0, 0, 0, 0, 0x3f, 0x01, 0, 0xef, 0, 0];
        assert_eq!(
            inline_image_size(&webp(b"VP8X", extended)),
            Some((320, 240))
        );
    }

    #[test]
    fn finds_a_jpeg_frame_after_large_metadata() {
        let mut jpeg = vec![0xff, 0xd8];
        for marker in [0xe1u8, 0xe2, 0xe2] {
            jpeg.extend([0xff, marker, 0xff, 0xff]);
            jpeg.extend(vec![0u8; 0xffff - 2]);
        }
        jpeg.extend([0xff, 0xff, 0xc4, 0, 3, 0]);
        jpeg.extend([0xff, 0xc2, 0, 17, 8, 0x00, 0xf0, 0x01, 0x40, 3]);
        assert_eq!(inline_image_size(&url(&jpeg)), Some((320, 240)));
    }

    #[test]
    fn unknown_images_keep_the_flat_estimate() {
        let truncated_png = url(&png(10, 10)[..20]);
        for image in [
            "https://example.com/a.png",
            "data:image/png;base64,YWJj",
            "data:image/png;base64,",
            "data:image/svg+xml,<svg/>",
            "data:image/png;base64,€€€€€€€€€€€€€€€€",
            truncated_png.as_str(),
            &url(&png(0, 10)),
            &url(&[0xff, 0xd8, 0xff, 0xda, 0, 0]),
        ] {
            assert_eq!(image_tokens(image, None), UNKNOWN_IMAGE_TOKENS, "{image}");
        }
    }
}
