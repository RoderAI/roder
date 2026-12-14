//! Virtualized messages for one pane. The list can request a row after
//! keyboard focus has moved to a different thread.
use super::*;
use crate::theme::ChromeColors;
use std::sync::Arc;

pub(super) fn transcript(
    frame: Arc<NativeViewState>,
    viewport: &Viewport<'_>,
    focus: &FocusHandle,
    colors: ChromeColors,
    accent: Rgba,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let Viewport {
        scroll,
        history,
        width,
        ..
    } = *viewport;
    let muted = colors.muted;
    let inset_timeline = needs_inset(&frame);
    let rows = history.rows.clone();
    let transcript = frame.clone();
    let tab = viewport.tab;
    let composer = focus.clone();
    let row_width = (width - px(2. * GUTTER)).min(px(CONTENT_WIDTH));
    let list = list(
        scroll.clone(),
        cx.processor(move |app, index: usize, window, cx| {
            let frame = &transcript;
            let i = match rows[index] {
                progress::Row::Message(i) => i,
                progress::Row::Progress { reply, open, .. } => {
                    let elapsed = frame.messages[reply]
                        .completed_reply
                        .as_ref()
                        .and_then(|r| r.elapsed);
                    return progress::button(reply, elapsed, open, colors, app, cx)
                        .into_any_element();
                }
            };
            let empty = crate::selection::Selection::default();
            let Some(mut row_state) = app.row_context(tab, &empty) else {
                return div().into_any_element();
            };
            let m = &frame.messages[i];
            let s = frame.as_ref();
            let user = m.role == "You";
            let inset_x = px(if user { 16. } else { 12. });
            let row = if !m.tools.is_empty() {
                crate::tool_rows::activity(i, frame, &row_state, window, cx)
            } else {
                let heading = div()
                    .text_size(px(typography::SMALL))
                    .line_height(px(16.))
                    .text_color(if user { accent } else { muted })
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(m.role);
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .text_size(px(typography::BODY))
                    .line_height(px(typography::BODY_LINE))
                    .text_color(rgb(theme::color(m.color, theme::color(s.text, 0xe2e3e7))))
                    .rounded_lg()
                    .min_w_0()
                    .when(!user, |d| d.w_full())
                    .px(inset_x)
                    .py(px(if user { 10. } else { 3. }))
                    .when(user, |d| {
                        d.bg(if s.custom_theme() {
                            rgb(theme::color(s.user_background, 0x28252d))
                        } else {
                            colors.selected
                        })
                        .rounded(px(14.))
                    })
                    .when(!user && m.role != "Roder", |d| d.child(heading))
                    .child(if matches!(m.role, "Roder" | "Plan") {
                        crate::markdown::render(i, m, accent, colors, &mut row_state, window, cx)
                            .into_any_element()
                    } else {
                        let text = StyledText::new(m.text.clone()).with_highlights(
                            row_state
                                .selection
                                .highlights((i, 0), &m.text, vec![], accent),
                        );
                        crate::selection::selectable(
                            div(),
                            (i, 0),
                            m.text.len(),
                            text.layout().clone(),
                            cx,
                        )
                        .id(("message", i))
                        .role(Role::Label)
                        .aria_label(m.text.clone())
                        .child(text)
                        .text_color(rgb(theme::color(m.color, theme::color(s.text, 0xe2e3e7))))
                        .into_any_element()
                    })
                    .when_some(m.detail.as_ref(), |d, detail| {
                        d.child(
                            label(("detail", i), detail.clone())
                                .font_family(crate::markdown::MONO)
                                .text_size(px(typography::CODE))
                                .line_height(px(typography::CODE_LINE)),
                        )
                    })
            };
            let bubble = row.when(!m.images.is_empty(), |row| {
                row.child(crate::images::gallery(
                    &m.images,
                    i,
                    row_width - inset_x * 2.,
                    colors,
                    &composer,
                    window,
                    cx,
                ))
            });
            transcript_row(bubble.max_w_full(), user)
                .when(user, |d| d.py(px(SUBMISSION_GAP)))
                .when(
                    !user && index == 0 && !s.older_history && !inset_timeline,
                    |d| d.pt(px(TOP_INSET)),
                )
                .into_any_element()
        }),
    )
    .flex_1()
    .min_h_0()
    .w_full();
    history::viewport(list, frame, viewport, colors, window, cx)
}
