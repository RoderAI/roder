use gpui::{prelude::*, *};
use std::path::{Path, PathBuf};

struct Picture {
    path: PathBuf,
    dragging: bool,
}

impl Render for Picture {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        img(self.path.clone())
            .size_full()
            .when(self.dragging, |image| image.w(px(96.)).h(px(72.)))
            .object_fit(ObjectFit::Contain)
    }
}

pub fn thumbnail(id: impl Into<ElementId>, path: PathBuf, height: f32) -> Stateful<Div> {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let preview = path.clone();
    div()
        .id(id)
        .role(Role::Image)
        .aria_label(name)
        .h(px(height))
        .min_w(px(height))
        .flex_none()
        .cursor_pointer()
        .on_drag(path.clone(), |path, _, _, cx| {
            cx.new(|_| Picture {
                path: path.clone(),
                dragging: true,
            })
        })
        .external_drag_payload(|path: &PathBuf, _, _| {
            Some(ExternalDragPayload::Files(FileDragPaths::new([(
                path.clone(),
                false,
            )])))
        })
        .on_click(move |_, _, cx| open(preview.clone(), cx))
        .child(
            img(crate::thumbnails::source(path))
                .size_full()
                .object_fit(ObjectFit::ScaleDown),
        )
}

pub(crate) fn open(path: PathBuf, cx: &mut App) {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let bounds = Bounds::centered(None, size(px(800.), px(600.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some(name.into()),
                ..Default::default()
            }),
            ..Default::default()
        },
        |_, cx| {
            cx.new(|_| Picture {
                path,
                dragging: false,
            })
        },
    )
    .detach_and_log_err(cx);
}

fn gallery_columns(count: usize, width: Pixels) -> usize {
    let limit = if width < px(410.) {
        1
    } else if width < px(640.) || count <= 2 || count == 4 {
        2
    } else if count > 6 && count % 4 != 1 {
        4
    } else {
        3
    };
    limit.min(count)
}

/// Resumed image inputs have a generated, URL-safe SHA-256 cache name.
/// Keep the real file for Finder drags and present its position in the gallery.
pub(crate) fn caption(path: &Path, index: usize) -> String {
    let cached = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|name| name.strip_prefix("image-"))
        .is_some_and(|id| {
            id.len() == 43
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        });
    if cached {
        format!("Image {}", index + 1)
    } else {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}

fn gallery_size(columns: usize) -> (f32, f32) {
    // Fixed slots prevent asynchronous image measurements from moving the
    // transcript. Cap the width even when the message spans the entire pane.
    let (width, height) = match columns {
        1 => (180., 112.),
        2 => (168., 104.),
        3 => (152., 100.),
        _ => (144., 92.),
    };
    (width * columns as f32 + 8. * (columns - 1) as f32, height)
}

pub(crate) fn gallery(
    paths: &[PathBuf],
    row: usize,
    available: Pixels,
    colors: crate::theme::ChromeColors,
    composer: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let columns = gallery_columns(paths.len(), available);
    let (width, height) = gallery_size(columns);
    let mut grid = div().flex().flex_col().gap_2().py_1().min_w_0();
    let mut taken = 0;
    let mut lines = paths.len().div_ceil(columns);
    while taken < paths.len() {
        // Balance partial rows, e.g. 7 images become 3 + 2 + 2.
        let count = (paths.len() - taken).div_ceil(lines);
        let mut line = div().flex().gap_2().w_full().min_w_0();
        for (index, path) in paths.iter().enumerate().skip(taken).take(count) {
            let name = caption(path, index);
            let dimensions = crate::thumbnails::dimensions(path, window, cx);
            let composer = composer.clone();
            let id = SharedString::from(format!("inline-{row}-{index}"));
            let focus_state = window.use_keyed_state(id.clone(), cx, |_, cx| {
                (
                    cx.focus_handle().tab_stop(true),
                    std::cell::Cell::new(false),
                )
            });
            let (focus, was_focused) = focus_state.read(cx);
            let focused = focus.is_focused(window);
            let reveal = !was_focused.replace(focused) && focused;
            let tile = thumbnail(id, path.clone(), height)
                .w_full()
                .min_w_0()
                .rounded_md()
                .border_1()
                .border_color(colors.border)
                .bg(colors.panel)
                .overflow_hidden()
                .track_focus(focus)
                .on_key_down(move |event, window, cx| {
                    let key = &event.keystroke;
                    match key.key.as_str() {
                        "tab" if key.modifiers.control => return,
                        "tab" if key.modifiers.shift => window.focus_prev(cx),
                        "tab" => window.focus_next(cx),
                        "escape" => window.focus(&composer, cx),
                        // GPUI activates focused clickable elements on key release.
                        "space" | "enter" if key.modifiers == Modifiers::default() => {
                            cx.stop_propagation();
                            return;
                        }
                        _ => return,
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .focus(|style| style.border_color(colors.ink))
                .hover(|style| style.border_color(colors.muted));
            let caption = div()
                .flex()
                .items_center()
                .gap_1()
                .text_size(px(11.))
                .text_color(colors.muted)
                .child(div().flex_1().min_w_0().truncate().child(name))
                .when_some(dimensions, |d, (w, h)| {
                    d.child(
                        crate::conversation::label(
                            SharedString::from(format!("size-{row}-{index}")),
                            format!("{w} × {h}"),
                        )
                        .flex_none(),
                    )
                });
            line = line.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(reveal, |d| {
                        d.relative().child(
                            canvas(
                                |bounds, window, _| window.request_autoscroll(bounds),
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        )
                    })
                    .child(tile)
                    .child(caption),
            );
        }
        if count < columns {
            for _ in count..columns {
                line = line.child(div().flex_1());
            }
        }
        grid = grid.child(line);
        taken += count;
        lines -= 1;
    }
    grid.w(px(width)).max_w_full()
}

#[cfg(test)]
mod tests {
    use super::{caption, gallery_columns, gallery_size};
    use gpui::px;

    #[test]
    fn restored_names_are_filtered_without_hiding_regular_filenames() {
        let cached = format!("image-{}_A-.png", "b".repeat(40));
        assert_eq!(caption(cached.as_ref(), 1), "Image 2");
        assert_eq!(caption("image-export.png".as_ref(), 0), "image-export.png");
        assert_eq!(gallery_size(1), (180., 112.));
        assert!(gallery_size(4).0 <= 640.);
    }

    #[test]
    fn image_grid_adapts_to_window_and_batch_size() {
        assert_eq!(gallery_columns(6, px(1080.)), 3);
        assert_eq!(gallery_columns(6, px(530.)), 2);
        assert_eq!(gallery_columns(6, px(350.)), 1);
        assert_eq!(gallery_columns(4, px(1080.)), 2);
        assert_eq!(gallery_columns(48, px(1080.)), 4);
    }
}
