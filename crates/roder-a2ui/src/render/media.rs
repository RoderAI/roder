//! Native media. Only bounded, inline raster data is passed to GPUI's image
//! decoder. External resources require an explicit click on a web link.

mod vector;

use super::{Theme, button, list, number, web_url};
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::{prelude::*, *};
use image::ImageDecoder as _;
use serde_json::Value;
use std::{io::Cursor, sync::Arc};

pub(super) fn render(kind: &str, p: &Value, theme: Theme, pixels: &mut usize) -> AnyElement {
    if *pixels == 0 {
        return div().into_any_element();
    }
    match kind {
        "Icon" => {
            *pixels = pixels.saturating_sub(96 * 96);
            vector::icon(p, theme)
        }
        "Svg" => {
            if *pixels < 512 * 512 {
                *pixels = 0;
                return div().into_any_element();
            }
            *pixels -= 512 * 512;
            vector::drawing(p, theme)
        }
        "ImageGrid" => {
            let cols = number(&p["columns"], 3.).clamp(1., 8.) as u16;
            let ratio = ratio(&p["aspectRatio"]).unwrap_or(1.);
            let mut grid = div()
                .grid()
                .grid_cols(cols)
                .w_full()
                .gap(px(number(&p["gap"], 2.).min(40.)));
            for (i, item) in list(&p["images"]).iter().take(64).enumerate() {
                if *pixels == 0 {
                    break;
                }
                let large = i == 0 && cols > 1 && p["layout"] == "bento";
                let tile = div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .when(large, |d| d.col_span(2).row_span(2))
                    .child(media("Image", item, theme, i, Some(ratio), pixels))
                    .when_some(item["caption"].as_str(), |d, label| {
                        d.child(caption(label.to_owned(), theme))
                    });
                grid = grid.child(tile);
            }
            grid.into_any_element()
        }
        _ => media(kind, p, theme, 0, None, pixels),
    }
}

fn caption(label: String, theme: Theme) -> Div {
    div()
        .truncate()
        .text_size(px(11.))
        .text_color(theme.muted)
        .child(label)
}

fn ratio(value: &Value) -> Option<f32> {
    let (w, h) = value.as_str()?.split_once('/')?;
    let ratio = w.trim().parse::<f32>().ok()? / h.trim().parse::<f32>().ok()?;
    (0.1..=10.).contains(&ratio).then_some(ratio)
}

fn raster(source: &str, pixels: &mut usize) -> Option<(Arc<Image>, u32, u32)> {
    let (mime, encoded) = source.strip_prefix("data:")?.split_once(";base64,")?;
    if encoded.len() > 1024 * 1024 || !matches!(mime, "image/png" | "image/jpeg" | "image/webp") {
        return None;
    }
    let bytes = STANDARD.decode(encoded).ok()?;
    let reader = Cursor::new(bytes.as_slice());
    let (format, dimensions) = match mime {
        "image/png" => (
            ImageFormat::Png,
            image::codecs::png::PngDecoder::new(reader)
                .ok()?
                .dimensions(),
        ),
        "image/jpeg" => (
            ImageFormat::Jpeg,
            image::codecs::jpeg::JpegDecoder::new(reader)
                .ok()?
                .dimensions(),
        ),
        "image/webp" => {
            let decoder = image::codecs::webp::WebPDecoder::new(reader).ok()?;
            // GPUI collects every WebP frame, so a pixel limit on one frame
            // would not bound an animation.
            if decoder.has_animation() {
                return None;
            }
            (ImageFormat::Webp, decoder.dimensions())
        }
        _ => return None,
    };
    let (w, h) = dimensions;
    if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 4_194_304 {
        return None;
    }
    // Account for the decoded dimensions before giving the data to GPUI.
    // Even very small PNG files can represent millions of pixels.
    *pixels = pixels.checked_sub((w * h) as usize)?;
    Some((Arc::new(Image::from_bytes(format, bytes)), w, h))
}

fn media(
    kind: &str,
    p: &Value,
    theme: Theme,
    index: usize,
    grid_ratio: Option<f32>,
    pixels: &mut usize,
) -> AnyElement {
    // Reserve a minimum tile cost for tiny images, fallbacks and link cards.
    *pixels = pixels.saturating_sub(64 * 64);
    let (symbol, default) = match kind {
        "Video" => ("▶", "Open video"),
        "AudioPlayer" => ("♫", "Open audio"),
        "Favicon" => ("↗", "Open website"),
        _ => ("▧", "Open image"),
    };
    let source = p["url"].as_str().unwrap_or_default();
    let label = ["title", "description", "alt"]
        .iter()
        .find_map(|k| p[k].as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(default)
        .to_owned();
    let fallback = p["fallback"]
        .as_str()
        .unwrap_or("Media unavailable")
        .to_owned();
    let disabled = p["disabled"] == true;
    let id = ("open-media", index);
    if !matches!(kind, "Video" | "AudioPlayer")
        && let Some((image, w, h)) = raster(source, pixels)
    {
        let variant = p["variant"].as_str().unwrap_or_default();
        let width = match (kind, variant) {
            ("Favicon", _) => number(&p["size"], 16.).clamp(10., 64.),
            ("CarouselMediaItem", _) => match p["size"].as_str() {
                Some("sm") => 160.,
                Some("lg") => 320.,
                _ => 240.,
            },
            (_, "avatar") => 40.,
            (_, "icon") => 24.,
            (_, "smallFeature") => 160.,
            _ => number(&p["width"], w as f32).clamp(12., 1024.),
        };
        let natural = match (kind, variant) {
            ("Favicon", _) | (_, "icon" | "avatar") => 1.,
            ("CarouselMediaItem", _) => 4. / 3.,
            _ => w as f32 / h as f32,
        };
        let aspect = grid_ratio
            .or_else(|| ratio(&p["aspectRatio"]))
            .unwrap_or(natural);
        let fit = match p["fit"].as_str() {
            Some("contain") => ObjectFit::Contain,
            Some("none") => ObjectFit::None,
            Some("fill") => ObjectFit::Fill,
            Some("scaleDown") => ObjectFit::ScaleDown,
            _ => ObjectFit::Cover,
        };
        let full = grid_ratio.is_some()
            || matches!(variant, "header" | "largeFeature")
            || p["width"] == "100%";
        let content = div()
            .id(("media-image", index))
            .role(Role::Image)
            .aria_label(label.clone())
            .overflow_hidden()
            .max_w_full()
            .aspect_ratio(aspect)
            .rounded(px(number(&p["radius"], 6.)))
            .when(variant == "avatar", |d| d.rounded_full())
            .when(p["frame"] == true, |d| {
                d.border_1().border_color(theme.border)
            })
            .when(full, |d| d.w_full())
            .when(!full, |d| d.w(px(width)))
            .when(p["height"].is_number(), |d| {
                d.h(px(number(&p["height"], 100.)))
            })
            .max_h(px(number(&p["maxHeight"], 480.)))
            .child(
                img(image)
                    .size_full()
                    .object_fit(fit)
                    .with_fallback(move || {
                        div()
                            .text_color(theme.muted)
                            .child(fallback.clone())
                            .into_any_element()
                    }),
            );
        if let Some(link) = p["href"].as_str().and_then(web_url) {
            return button(id, label, theme, disabled, move |_, _, cx| {
                cx.open_url(&link)
            })
            .child(content)
            .into_any_element();
        }
        return content.into_any_element();
    }
    let Some(link) = web_url(p["href"].as_str().unwrap_or(source)) else {
        return div()
            .text_color(theme.muted)
            .text_size(px(12.))
            .when(p["hideOnFailure"] != true, |d| d.child(fallback))
            .into_any_element();
    };
    let host = url::Url::parse(&link)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default();
    let open = button(
        id,
        format!("{label} · {host}"),
        theme,
        disabled,
        move |_, _, cx| cx.open_url(&link),
    )
    .flex()
    .items_center()
    .min_w_0()
    .rounded(px(8.))
    .bg(theme.panel);
    if kind == "Favicon" {
        let initial = host
            .trim_start_matches("www.")
            .chars()
            .next()
            .unwrap_or('↗')
            .to_uppercase()
            .to_string();
        return open
            .size(px(number(&p["size"], 16.).clamp(16., 48.)))
            .justify_center()
            .text_color(theme.accent)
            .text_size(px(11.))
            .child(initial)
            .into_any_element();
    }
    open.p(px(9.))
        .gap(px(8.))
        .text_size(px(13.))
        .line_height(px(17.))
        .child(div().text_color(theme.accent).child(symbol))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(label))
                .child(caption(host, theme)),
        )
        .child(div().text_color(theme.muted).child("↗"))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Cursor, Engine, STANDARD, raster};

    #[test]
    fn inline_media_accepts_rasters_only() {
        let mut data = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(5, 3)
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        let encoded = STANDARD.encode(data.into_inner());
        let url = format!("data:image/png;base64,{encoded}");
        let mut pixels = 20;
        let (_, width, height) = raster(&url, &mut pixels).unwrap();
        assert_eq!((width, height), (5, 3));
        assert_eq!(pixels, 5);
        assert!(raster(&url, &mut pixels).is_none());
        let mut budget = 1024;
        assert!(raster(&format!("data:image/jpeg;base64,{encoded}"), &mut budget).is_none());
        assert!(raster("file:///tmp/test.jpg", &mut budget).is_none());
        assert!(raster("data:image/svg+xml;base64,PHN2Zy8+", &mut budget).is_none());
    }
}
