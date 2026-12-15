//! The shared controller owns the editable document. GPUI shapes the text,
//! places the caret and translates pointer positions into document coordinates.
use crate::workspace::Workspace;
use crate::{
    conversation::{Viewport, attachments},
    theme::ChromeColors,
    typography,
};
use gpui::{prelude::*, *};
use roder_tui::{NativeInput, NativeViewState};
use std::{cell::Cell, rc::Rc};

type CaretPosition = (usize, Pixels, Size<Pixels>);

#[derive(Default, Clone)]
pub(crate) struct DraftScroll {
    pub(crate) handle: ScrollHandle,
    // Keep wheel scroll independent of repaints, including the activity animation.
    last_caret: Rc<Cell<Option<CaretPosition>>>,
}

fn caret_scroll(y: Pixels, line: Pixels, height: Pixels) -> Pixels {
    if y < px(0.) {
        -y
    } else {
        (height - y - line).min(px(0.))
    }
}

pub fn byte_offset(text: &str, position: (usize, usize)) -> usize {
    let mut line = 0;
    let mut column = 0;
    for (byte, ch) in text.char_indices() {
        if (line, column) == position {
            return byte;
        }
        if ch == '\n' {
            line += 1;
            column = 0;
        } else {
            column += 1;
        }
    }
    text.len()
}

pub fn field(
    state: &NativeViewState,
    colors: ChromeColors,
    accent: Rgba,
    viewport: &Viewport<'_>,
    editor: &Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let ink = colors.selected_ink;
    let muted = colors.composer_placeholder();
    let scroll = window
        .use_keyed_state(
            SharedString::from(format!("draft-scroll-{}", state.thread_id)),
            cx,
            |_, _| DraftScroll::default(),
        )
        .read(cx)
        .clone();
    let handle = scroll.handle.clone();
    let queued = viewport.queue_height(state.queued.len());
    let attachments = if state.attachments.is_empty() {
        px(0.)
    } else {
        px(attachments::HEIGHT)
    };
    let height = viewport.height
        - px(if state.goal.is_some() {
            crate::conversation::objectives::GOAL_HEIGHT + if viewport.short() { 4. } else { 8. }
        } else {
            0.
        });
    let minimum = px(if viewport.short() {
        typography::PRIMARY_LINE
    } else {
        38.
    });
    let limit = (height * 0.32)
        .min(height - px(220.) - queued - attachments)
        .clamp(minimum, px(264.));
    let editing = viewport.active
        && editor.switcher.is_none()
        && state.palette.is_none()
        && state.panel.is_none();
    let (value, caret, mark) = if editing {
        editor.document()
    } else {
        // Other panes and popovers share a single keyboard input handler.
        (state.composer.clone(), 0..0, None)
    };
    let cursor = caret.end;
    let placeholder = value.is_empty();
    // A final space gives the empty line after a trailing newline a layout box.
    let display = if placeholder {
        "Ask Roder anything".to_owned()
    } else {
        format!("{value} ")
    };
    let selection = state.selection.filter(|_| editing).map(|(a, b)| {
        (
            byte_offset(&value, a)..byte_offset(&value, b),
            HighlightStyle {
                background_color: Some(accent.opacity(0.28).into()),
                ..Default::default()
            },
        )
    });
    let highlights = if let Some(mark) = mark {
        Some((
            mark,
            HighlightStyle {
                underline: Some(UnderlineStyle {
                    thickness: px(1.),
                    color: Some(accent.into()),
                    wavy: false,
                }),
                ..Default::default()
            },
        ))
    } else {
        selection
    };
    let text = StyledText::new(display).with_highlights(highlights);
    let layout = text.layout().clone();
    if editing {
        *editor.layout.borrow_mut() = Some(layout.clone());
    }
    let hit = layout.clone();
    let thread = state.thread_id.clone();
    let content = div()
        .relative()
        .text_size(px(typography::PRIMARY))
        .line_height(px(typography::PRIMARY_LINE))
        .mx(px(6.))
        .min_h(minimum)
        .text_color(if placeholder { muted } else { ink })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                app.selection.clear();
                cx.notify();
                let byte = hit
                    .index_for_position(e.position)
                    .unwrap_or_else(|closest| closest)
                    .min(value.len());
                if app.composition.is_some() {
                    return;
                }
                let prefix = &value[..byte];
                app.send(NativeInput::PositionComposer {
                    thread: thread.clone(),
                    line: prefix.bytes().filter(|b| *b == b'\n').count(),
                    column: prefix.rsplit('\n').next().unwrap_or("").chars().count(),
                    extend: e.modifiers.shift,
                });
            }),
        )
        .child(text)
        .when(editing, |d| {
            d.child(self::caret(layout, cursor, scroll, accent))
        });
    div().child(
        div()
            .id("draft-scroll")
            .max_h(limit)
            .overflow_y_scroll()
            .track_scroll(&handle)
            .child(content),
    )
}

pub(crate) fn caret(
    layout: TextLayout,
    cursor: usize,
    scroll: DraftScroll,
    accent: Rgba,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            if let Some(origin) = layout.position_for_index(cursor) {
                let view = scroll.handle.bounds();
                let offset = scroll.handle.offset();
                let y = origin.y - view.top();
                let caret = Some((cursor, y - offset.y, view.size));
                if scroll.last_caret.replace(caret) != caret {
                    let delta = caret_scroll(y, layout.line_height(), view.size.height);
                    if delta != px(0.) {
                        scroll.handle.set_offset(point(offset.x, offset.y + delta));
                        window.request_animation_frame();
                    }
                }
                window.paint_quad(fill(
                    Bounds::new(origin, size(px(1.5), layout.line_height())),
                    accent,
                ));
            }
        },
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::caret_scroll;
    use gpui::px;

    #[test]
    fn scrolls_only_when_the_caret_leaves_the_draft() {
        assert_eq!(caret_scroll(px(0.), px(19.), px(38.)), px(0.));
        assert_eq!(caret_scroll(px(19.), px(19.), px(38.)), px(0.));
        assert_eq!(caret_scroll(px(38.), px(19.), px(38.)), px(-19.));
        assert_eq!(caret_scroll(px(-19.), px(19.), px(38.)), px(19.));
    }
}
