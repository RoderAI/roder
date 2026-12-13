//! Icons and constrained geometric drawings for agent-authored surfaces.

use super::{Theme, list, number};
use gpui::{prelude::*, *};
use serde_json::Value;
use std::sync::Arc;

// Path data only. Never treat a supplied value as SVG markup or a file name.
fn path_data(path: &str) -> bool {
    path.len() <= 4096
        && path.trim_ascii_start().starts_with(['M', 'm'])
        && path.bytes().all(|b| {
            b.is_ascii_digit()
                || matches!(b, b' ' | b'\n' | b'\r' | b'\t')
                || b"mMlLhHvVqQtTcCsSaAzZeE,.-+".contains(&b)
        })
}

fn named_path(name: &str) -> &'static str {
    match name {
        "add" | "plus" => "M12 4v16M4 12h16",
        "arrowBack" | "arrow-left" => "M20 12H4m7-7-7 7 7 7",
        "arrowForward" | "arrow-right" => "M4 12h16m-7-7 7 7-7 7",
        "check" => "M3 12l6 6L21 6",
        "close" | "x" => "M5 5l14 14M5 19 19 5",
        "attachFile" | "paperclip" => {
            "M18 10 9 19a4 4 0 0 1-6-6l10-10a5 5 0 0 1 7 7L10 20M7 15l9-9"
        }
        "download" => "M12 3v12m-5-5 5 5 5-5M3 16v4h18v-4",
        "upload" => "M12 15V3m-5 5 5-5 5 5M3 13v7h18v-7",
        "share" => {
            "M8 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0M21 5a3 3 0 1 1-6 0 3 3 0 0 1 6 0M21 19a3 3 0 1 1-6 0 3 3 0 0 1 6 0M8 10.5l7-4M8 13.5l7 4"
        }
        "favorite" | "favoriteOff" | "heart" => "M12 21 4 13C-3 5 7 0 12 7c5-7 15-2 8 6Z",
        "star" | "starHalf" | "starOff" => "M12 2l3 7 7 1-5 5 1 7-6-4-6 4 1-7-5-5 7-1Z",
        "search" => "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0M15 15l6 6",
        "person" | "user" => "M16 7a4 4 0 1 1-8 0 4 4 0 0 1 8 0M4 21a8 7 0 0 1 16 0",
        "accountCircle" => {
            "M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0M15 9a3 3 0 1 1-6 0 3 3 0 0 1 6 0M5 19q7-9 14 0"
        }
        "warning" | "triangle-alert" => "M2 20 12 3l10 17ZM12 10v4m0 3v.1",
        "help" | "circle-help" => {
            "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0M9 9a3 3 0 1 1 5 2l-2 2v1m0 3v.1"
        }
        "info" => "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0M12 8v.1m0 3v5",
        "error" => "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0M12 7v6m0 3v.1",
        "play" => "M6 3v18l15-9Z",
        "pause" => "M7 4v16M17 4v16",
        "stop" => "M5 5h14v14H5Z",
        "fastForward" => "M3 5v14l9-7ZM12 5v14l9-7Z",
        "skipNext" => "M5 5v14l11-7ZM19 5v14",
        "rewind" => "M21 5v14l-9-7ZM12 5v14l-9-7Z",
        "skipPrevious" => "M19 5v14L8 12ZM5 5v14",
        "volumeMute" => "M7 9h4l5-5v16l-5-5H7Z",
        "volumeOff" | "volume-x" => "M3 9h4l5-5v16l-5-5H3ZM16 9l6 6m0-6-6 6",
        "volumeDown" => "M3 9h4l5-5v16l-5-5H3ZM16 8q4 4 0 8",
        "volumeUp" | "volume-2" => "M3 9h4l5-5v16l-5-5H3ZM16 8q4 4 0 8M19 5q6 7 0 14",
        "photo" | "image" => "M3 4h18v16H3ZM3 17l6-6 6 6 3-3 3 3M15 9h.1",
        "home" | "house" => "M2 11 12 3l10 8M5 9v12h14V9",
        "payment" | "credit-card" => "M2 5h20v14H2ZM2 10h20M6 15h3",
        "calendarToday" | "calendar" => "M3 5h18v16H3ZM3 10h18M7 3v4m10-4v4",
        "event" => "M3 5h18v16H3ZM3 10h18M7 3v4m10-4v4M14 14h3v3h-3Z",
        "locationOn" | "map-pin" => {
            "M12 22Q4 16 4 10a8 8 0 0 1 16 0q0 6-8 12ZM15 10a3 3 0 1 1-6 0 3 3 0 0 1 6 0"
        }
        "mail" => "M2 5h20v14H2ZM2 6l10 8 10-8",
        "menu" => "M4 6h16M4 12h16M4 18h16",
        "moreHoriz" | "ellipsis" => "M5 12h.1M12 12h.1M19 12h.1",
        "moreVert" | "ellipsis-vertical" => "M12 5v.1M12 12v.1M12 19v.1",
        "folder" => "M2 5h7l3 3h10v12H2Z",
        "delete" | "trash" => "M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15M10 10v7M14 10v7",
        "edit" | "pencil" => "M3 21l2-6L17 3l4 4L9 19ZM14 6l4 4",
        "lock" => "M5 10h14v11H5ZM8 10V7a4 4 0 0 1 8 0v3M12 14v3",
        "lockOpen" | "lock-open" => "M5 10h14v11H5ZM8 10V7a4 4 0 0 1 8 0M12 14v3",
        "send" => "M2 11 22 2l-8 20-3-9ZM11 13 22 2",
        "shoppingCart" | "shopping-cart" => "M2 4h3l3 12h11l3-9H6M9 20h.1M18 20h.1",
        "refresh" | "refresh-cw" => "M20 11a8 8 0 1 0 0 4M20 5v6h-6",
        "visibility" | "visibilityOff" | "eye" => {
            "M2 12q10-15 20 0-10 15-20 0ZM15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0"
        }
        "notifications" | "notificationsOff" | "bell" => {
            "M4 17h16l-2-5V9a6 6 0 0 0-12 0v3ZM10 20q2 2 4 0"
        }
        "call" | "phone" => "M3 3h5l2 5-3 3 6 6 3-3 5 2v5Q3 21 3 3Z",
        "camera" => "M3 7h5l2-3h4l2 3h5v13H3ZM16 13a4 4 0 1 1-8 0 4 4 0 0 1 8 0",
        "print" | "printer" => "M6 8V3h12v5M6 17H2V8h20v9h-4M6 13h12v8H6Z",
        "settings" => {
            "M3 7h5m4 0h9M3 17h9m4 0h5M12 7a2 2 0 1 1-4 0 2 2 0 0 1 4 0M16 17a2 2 0 1 1-4 0 2 2 0 0 1 4 0"
        }
        _ => "M12 3 21 12 12 21 3 12Z",
    }
}

fn icon_svg(p: &Value) -> String {
    let name = p["name"].as_str().unwrap_or_default();
    let custom = p["name"]["svgPath"].as_str().filter(|d| path_data(d));
    let path = custom.unwrap_or_else(|| named_path(name));
    let fill = if custom.is_some() || matches!(name, "favorite" | "star") {
        "currentColor"
    } else {
        "none"
    };
    let strike = if matches!(name, "visibilityOff" | "notificationsOff") {
        "M3 3l18 18"
    } else {
        ""
    };
    let half = if name == "starHalf" {
        r#"<path d="M12 2V18l-6 4 1-7-5-5 7-1Z" fill="currentColor"/>"#
    } else {
        ""
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">{half}<path d="{path}{strike}" fill="{fill}" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"/></svg>"#
    )
}

pub(super) fn icon(p: &Value, theme: Theme) -> AnyElement {
    let name = p["name"].as_str().unwrap_or_default();
    let xml = icon_svg(p);
    let size = match p["size"].as_str() {
        Some("sm") => 14.,
        Some("lg") => 22.,
        Some("xl") => 28.,
        _ => number(&p["size"], 18.).clamp(8., 96.),
    };
    let color = p["color"]
        .as_str()
        .and_then(|s| Rgba::try_from(s).ok())
        .map(Hsla::from)
        .unwrap_or(match name {
            "warning" | "error" => theme.danger,
            _ => theme.text,
        });
    div()
        .id("media-icon")
        .size(px(size))
        .flex_none()
        .text_color(color)
        .when_some(p["label"].as_str(), |d, label| {
            d.role(Role::Image).aria_label(label.to_owned())
        })
        .child(svg().data(xml.as_bytes()).size_full())
        .into_any_element()
}

// Build geometry from the catalog's structured properties. Element names and
// attribute names are constants; the only string values accepted from a
// document are hex colors and numeric path commands.
fn geometry(p: &Value, theme: Theme) -> Option<Vec<u8>> {
    let [x, y, w, h]: [f32; 4] = p["viewBox"]
        .as_str()
        .unwrap_or("0 0 24 24")
        .split_ascii_whitespace()
        .take(5)
        .map(|n| n.parse().ok())
        .collect::<Option<Vec<_>>>()?
        .try_into()
        .ok()?;
    if ![x, y, w, h].iter().all(|n| n.abs() <= 4096.) || w < 1. || h < 1. {
        return None;
    }
    let mut xml = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="{x} {y} {w} {h}">"#
    );
    let color = theme.text.to_rgb();
    let foreground = format!(
        "#{:02x}{:02x}{:02x}",
        (color.r * 255.) as u8,
        (color.g * 255.) as u8,
        (color.b * 255.) as u8
    );
    for (kind, keys) in [
        ("path", &[][..]),
        ("circle", &["cx", "cy", "r"]),
        ("rect", &["x", "y", "width", "height", "rx"]),
        ("line", &["x1", "y1", "x2", "y2"]),
    ] {
        for item in list(&p[format!("{kind}s")]).iter().take(64) {
            if xml.len() > 32_768 {
                return None;
            }
            xml.push_str(&format!("<{kind}"));
            if kind == "path" {
                let d = item["d"].as_str().filter(|d| path_data(d))?;
                xml.push_str(&format!(r#" d="{d}""#));
            }
            for key in keys {
                let n = item[key].as_f64().unwrap_or(0.).clamp(-4096., 4096.);
                xml.push_str(&format!(r#" {key}="{n}""#));
            }
            for (key, default) in [("fill", foreground.as_str()), ("stroke", "none")] {
                let value = item[key]
                    .as_str()
                    .or_else(|| p[key].as_str())
                    .unwrap_or(default);
                let paint = match value {
                    "none" => "none",
                    hex if hex.starts_with('#')
                        && [4, 5, 7, 9].contains(&hex.len())
                        && hex[1..].bytes().all(|b| b.is_ascii_hexdigit()) =>
                    {
                        hex
                    }
                    _ => &foreground,
                };
                xml.push_str(&format!(r#" {key}="{paint}""#));
            }
            let stroke = number(&item["strokeWidth"], number(&p["strokeWidth"], 1.)).min(64.);
            xml.push_str(&format!(r#" stroke-width="{stroke}"/>"#));
        }
    }
    xml.push_str("</svg>");
    Some(xml.into_bytes())
}

pub(super) fn drawing(p: &Value, theme: Theme) -> AnyElement {
    let size = number(&p["size"], 96.);
    let label = p["label"].as_str().unwrap_or("Drawing").to_owned();
    let Some(bytes) = geometry(p, theme) else {
        return div()
            .text_color(theme.muted)
            .child(label)
            .into_any_element();
    };
    div()
        .id("media-svg")
        .role(Role::Image)
        .aria_label(label)
        .w(px(number(&p["width"], size)))
        .max_w_full()
        .h(px(number(&p["height"], size)))
        .child(img(Arc::new(Image::from_bytes(ImageFormat::Svg, bytes))).size_full())
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Theme, geometry, icon_svg, path_data};
    use serde_json::json;

    #[test]
    fn path_data_allows_svg_numbers_and_whitespace_within_the_byte_limit() {
        let path = " \n\tm1.5e-2 3E+1L.1 0z";
        assert!(path_data(path));
        assert!(icon_svg(&json!({"name":{"svgPath":path}})).contains(path));
        assert!(!path_data(&format!("{}M1 2", " ".repeat(4096))));
        assert!(!path_data(" \nM1 2\"/><image/>"));
    }

    #[test]
    fn related_icons_have_distinct_silhouettes_or_fills() {
        let icon = |name: &str| icon_svg(&json!({"name":name}));
        let half = icon("starHalf");
        assert!(half.contains(r#"fill="currentColor""#));
        assert!(half.contains(r#"fill="none""#));
        for (a, b) in [
            ("star", "starHalf"),
            ("starHalf", "starOff"),
            ("skipNext", "fastForward"),
            ("skipPrevious", "rewind"),
            ("volumeUp", "volumeDown"),
            ("volumeMute", "volumeOff"),
            ("share", "upload"),
            ("accountCircle", "person"),
            ("event", "calendarToday"),
            ("info", "error"),
        ] {
            assert_ne!(icon(a), icon(b), "{a} and {b}");
        }
    }

    #[test]
    fn drawing_accepts_geometry_without_freeform_markup() {
        let t = Theme::default();
        let shapes = json!({"paths":[{"d":"M0 1L4 2Z"}],"fill":"url(https://example.org/)"});
        let data = String::from_utf8(geometry(&shapes, t).unwrap()).unwrap();
        assert!(data.contains("M0 1L4 2Z"));
        assert!(!data.contains("example.org"));
        let invalid = json!({"paths":[{"d":"M0 1\"/><image/>"}]});
        assert!(geometry(&invalid, t).is_none());
        assert!(geometry(&json!({"viewBox":"0 0 NaN 100"}), t).is_none());
    }
}
