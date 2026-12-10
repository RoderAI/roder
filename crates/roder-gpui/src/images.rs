use gpui::{prelude::*, *};
use std::path::PathBuf;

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
        .aria_label(name.clone())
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
        .on_click(move |_, _, cx| {
            let path = preview.clone();
            let bounds = Bounds::centered(None, size(px(800.), px(600.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some(name.clone().into()),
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
        })
        .child(
            img(crate::thumbnails::source(path))
                .size_full()
                .object_fit(ObjectFit::Contain),
        )
}
