//! The shared controller owns the editable document. GPUI shapes the text,
//! places the caret and translates pointer positions into document coordinates.
use crate::workspace::Workspace;
use gpui::{prelude::*, *};
use roder_tui::{NativeInput, NativeViewState};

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
    ink: Rgba,
    muted: Rgba,
    accent: Rgba,
    editor: &Workspace,
    cx: &Context<Workspace>,
) -> Div {
    let editing = state.palette.is_none() && state.panel.is_none();
    let (value, caret, mark) = if editing {
        editor.document()
    } else {
        // The popover owns keyboard focus. Keep the underlying draft visible.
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
    let selection = state.selection.map(|(a, b)| {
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
    *editor.layout.borrow_mut() = Some(layout.clone());
    let hit = layout.clone();
    let thread = state.thread_id.clone();
    div()
        .relative()
        .text_size(px(14.))
        .line_height(px(21.))
        .mx(px(6.))
        .min_h(px(38.))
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
            d.child(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, _| {
                        if let Some(origin) = layout.position_for_index(cursor) {
                            window.paint_quad(fill(
                                Bounds::new(origin, size(px(1.5), layout.line_height())),
                                accent,
                            ));
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
        })
}
