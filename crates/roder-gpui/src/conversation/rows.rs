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
    let fold = history.fold.clone();
    let transcript = frame.clone();
    let tab = viewport.tab;
    let composer = focus.clone();
    let row_width = (width - px(2. * GUTTER)).min(px(CONTENT_WIDTH));
    let list = list(
        scroll.clone(),
        cx.processor(move |app, index: usize, window, cx| {
            let frame = &transcript;
            let message = |i: usize,
                           app: &mut Workspace,
                           window: &mut Window,
                           cx: &mut Context<Workspace>| {
                let empty = crate::selection::Selection::default();
                let Some(mut row_state) = app.row_context(tab, &empty) else {
                    return div().into_any_element();
                };
                let m = &frame.messages[i];
                let (body, names) = crate::images::message_parts(m);
                let s = frame.as_ref();
                let user = m.role == "You";
                let error = m.role == "Error";
                let network = error && (body.contains("error sending request for url") || body.contains("error trying to connect") || body.contains("request timed out"));
                let inset_x = px(if user { 16. } else { 12. });
                let row = if matches!(m.role, "Compacting" | "Compaction") {
                    compaction::row(i, m, row_state.selection, colors, accent, cx)
                } else if !m.tools.is_empty() {
                    crate::tool_rows::activity(i, frame, &row_state, window, cx)
                } else {
                    let heading = div()
                        .text_size(px(typography::SMALL))
                        .line_height(px(16.))
                        .text_color(if user { accent } else { muted })
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if network { "Connection interrupted" } else { m.role })
                        .when_some(m.detail.clone().filter(|_| error), |d, count| d.child(format!(" · {count} occurrences")));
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
                        .py(px(if user { 10. } else { 5. }))
                        .when(error, |d| d.bg(colors.ink.opacity(0.045)).text_color(colors.ink).py(px(10.)))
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
                            crate::markdown::render(
                                i,
                                m,
                                accent,
                                colors,
                                &mut row_state,
                                window,
                                cx,
                            )
                            .into_any_element()
                        } else if network {
                            let diagnostic = body.to_owned();
                            div().id(("network-error",i))
                                .tooltip(move |_,cx| cx.new(|_| crate::icons::Tip(diagnostic.clone(),colors)).into())
                                .child("Could not reach the provider. Check your connection, then retry.")
                                .into_any_element()
                        } else if body.is_empty() {
                            div().hidden().h_0().into_any_element()
                        } else {
                            let text = StyledText::new(body.to_owned()).with_highlights(
                                row_state.selection.highlights((i, 0), body, vec![], accent),
                            );
                            crate::selection::selectable(
                                div(),
                                (i, 0),
                                body.len(),
                                text.layout().clone(),
                                cx,
                            )
                            .id(("message", i))
                            .role(Role::Label)
                            .aria_label(body.to_owned())
                            .child(text)
                            .text_color(rgb(theme::color(m.color, theme::color(s.text, 0xe2e3e7))))
                            .into_any_element()
                        })
                        .when_some(m.detail.as_ref().filter(|_| !error), |d, detail| {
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
                        (&m.images, &names),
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
            };
            let progress::Row::Progress { reply, open, .. } = rows[index] else {
                return message(rows[index].source(), app, window, cx);
            };
            let elapsed = frame.messages[reply]
                .completed_reply
                .as_ref()
                .and_then(|r| r.elapsed);
            let motion = fold.as_ref().filter(|f| f.reply == reply && !open);
            let mut tint = colors;
            if let Some(f) = motion {
                tint.muted = muted.blend(colors.ink.opacity(f.glow));
            }
            let header = progress::button(reply, elapsed, open, tint, app, cx);
            let Some(f) = motion.filter(|f| f.remaining > 0. && f.height > px(0.)) else {
                return header.into_any_element();
            };
            // Clip instead of scaling text. Keep the retiring rows out of
            // hit testing while the header remains available to reopen.
            let mut work = div().absolute().bottom_0().w_full().flex().flex_col();
            for &(source, height, inset) in f.items.iter() {
                work = work.child(
                    div()
                        .relative()
                        .flex_none()
                        .h(height)
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .top(-inset)
                                .w_full()
                                .child(message(source, app, window, cx)),
                        ),
                );
            }
            // Crossfade at full text height instead of clipping through the
            // label. The work stays bottom-aligned when following the tail.
            let label = px(progress::HEADER_HEIGHT);
            let retiring = div()
                .relative()
                .overflow_hidden()
                .h(f.height * f.remaining)
                .child(work.opacity(f.remaining.powi(3)))
                .child(div().absolute().inset_0().occlude());
            if f.manual {
                return div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .child(header)
                    .child(retiring)
                    .into_any_element();
            }
            div()
                .relative()
                .w_full()
                .h(label + (f.height - label) * f.remaining)
                .child(div().absolute().bottom_0().w_full().child(retiring))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .w_full()
                        .opacity((1. - 2. * f.remaining).clamp(0., 1.))
                        .child(header),
                )
                .into_any_element()
        }),
    )
    .flex_1()
    .min_h_0()
    .pb(history.tail_room.padding(scroll, viewport.height))
    .w_full();
    history::viewport(list, frame, viewport, colors, window, cx)
}
