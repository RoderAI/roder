mod activity;
pub(crate) mod compaction;
mod composer_motion;
mod history;
mod mentions;
mod objectives;
pub(crate) mod progress;
mod queue;
mod rows;
mod toolbar;

const CONTENT_WIDTH: f32 = 736.;
const GUTTER: f32 = 30.;
const TOP_INSET: f32 = 8.;
const SUBMISSION_GAP: f32 = 8.;
use crate::{
    theme, typography,
    workspace::{Workspace, control},
};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use gpui::{prelude::*, *};
pub(crate) use history::{estimate_rows, update_list};
use roder_tui::{NativeInput, NativeViewState};

pub(crate) fn key(code: KeyCode, mods: KeyModifiers) -> Event {
    Event::Key(KeyEvent::new(code, mods))
}
pub(crate) fn label(id: impl Into<ElementId>, text: String) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Label)
        .aria_label(text.clone())
        .child(text)
}

pub(crate) struct Viewport<'a> {
    pub scroll: &'a ListState,
    pub history: &'a crate::workspace::History,
    pub rail_inset: Pixels,
    pub width: Pixels,
    pub height: Pixels,
    pub split: bool,
    pub active: bool,
    pub tab: usize,
}

fn transcript_row(child: impl IntoElement, user: bool) -> Div {
    div().w_full().px(px(GUTTER)).child(
        div()
            .w_full()
            .max_w(px(CONTENT_WIDTH))
            .mx_auto()
            .flex()
            .when(user, |d| d.justify_end())
            .child(child),
    )
}

fn needs_inset(s: &NativeViewState) -> bool {
    s.messages.is_empty() || !s.team.is_empty()
}

impl Viewport<'_> {
    pub(crate) fn short(&self) -> bool {
        self.height < px(330.)
    }

    pub(crate) fn attachment_limit(&self) -> Pixels {
        if self.short() { px(42.) } else { px(120.) }
    }

    pub(crate) fn queue_height(&self, count: usize) -> Pixels {
        let limit = if self.short() { 1 } else { 3 };
        px(count.min(limit) as f32 * queue::ROW)
    }
}

pub(crate) fn conversation(
    frame: std::sync::Arc<NativeViewState>,
    viewport: Viewport<'_>,
    focus: &FocusHandle,
    editor: &Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    let Viewport {
        scroll,
        history,
        width,
        ..
    } = viewport;
    let s = &*frame;
    let colors = theme::ChromeColors::new(Some(s));
    let accent = if s.custom_theme() {
        rgb(theme::color(s.accent, 0xf38ace))
    } else {
        colors.ink
    };
    let bg = rgb(s
        .background
        .map_or(theme::GROUND, |c| theme::color(c, theme::GROUND)));
    let ink = colors.ink;
    let show_status = s.status_running || s.status != "Ready";
    let history_notice = history::notice(s, history, colors, cx);
    let centered = || {
        div()
            .w_full()
            .max_w(px(CONTENT_WIDTH + 2. * GUTTER))
            .mx_auto()
            .px(px(GUTTER))
    };
    // Keep the viewport flush with the tabs. Without a fixed header, the
    // inset belongs to the first message so it scrolls away with that row.
    let inset_timeline = needs_inset(s);
    let mut timeline = div()
        .id("conversation")
        .min_h_0()
        .flex_1()
        .flex()
        .flex_col()
        .w_full()
        .when(inset_timeline, |d| d.pt(px(TOP_INSET)))
        .pb(px(if history_notice.is_some() || show_status {
            8.
        } else {
            12.
        }))
        .gap_2();
    if !s.team.is_empty() {
        let mut team = div().flex().flex_wrap().gap_2();
        for (i, (id, title, selected)) in s.team.iter().enumerate() {
            let id = id.clone();
            team = team.child(
                control(("member", i), title.clone())
                    .when(*selected, |d| d.text_color(accent))
                    .on_click(cx.listener(move |app, _, _, _| {
                        app.send(NativeInput::TeamMember(id.clone()))
                    })),
            );
        }
        timeline = timeline.child(centered().child(team));
    }
    if Workspace::shows_welcome(s) {
        timeline = timeline.child(editor.welcome(s, colors, cx));
    }
    if !history.rows.is_empty() {
        timeline = timeline.child(rows::transcript(
            frame.clone(),
            &viewport,
            focus,
            colors,
            accent,
            window,
            cx,
        ));
    }
    let tab = viewport.tab;
    let short = viewport.short();
    let mut footer = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .max_w(px(CONTENT_WIDTH))
        .mx_auto()
        .gap_2()
        .when(short, |d| d.gap_1());
    let suggestions = if !viewport.active {
        0
    } else if short {
        2
    } else {
        6
    };
    for (i, name) in s
        .suggestions
        .iter()
        .enumerate()
        .skip(
            s.selected_suggestion
                .saturating_sub(if short { 1 } else { 4 }),
        )
        .take(suggestions)
    {
        let name = name.clone();
        footer =
            footer.child(
                control(("suggestion", i), format!("/{name}"))
                    .when(i == s.selected_suggestion, |d| d.text_color(accent))
                    .on_click(cx.listener(move |app, _, _, _| {
                        app.send(NativeInput::Suggestion(name.clone()))
                    })),
            );
    }
    if !s.plan_steps.is_empty() {
        footer = footer.child(objectives::plan(s, &viewport, colors, accent, cx));
    }
    if !viewport.active
        && let Some(goal) = &s.goal
    {
        footer = footer.child(objectives::goal(goal, colors, false));
    }
    for widget in &s.widgets {
        footer = footer.child(widget.clone());
    }
    for event in s.events.iter().rev().take(5) {
        footer = footer.child(event.clone());
    }
    if show_status || history_notice.is_some() {
        footer = footer.child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .px_3()
                .children(history_notice)
                .when(show_status, |d| {
                    d.child(activity::line(s, colors, bg, window, cx))
                }),
        );
    }
    let reveal = composer_motion::Reveal::for_pane(&viewport, window, cx);
    if viewport.active || reveal.amount > 0. {
        let drop_ink = if s.custom_theme() {
            theme::readable_ink(colors.selected, accent, accent)
        } else {
            rgb(0x87bfff)
        };
        // Paint only the existing outline and surface so hovering never moves the draft.
        let highlight = move |d: StyleRefinement| {
            d.border_color(drop_ink)
                .bg(colors.selected.blend(drop_ink.opacity(0.12)))
                .shadow(vec![
                    BoxShadow::new(px(0.), px(0.), drop_ink.opacity(0.35).into())
                        .spread_radius(px(2.)),
                ])
        };
        let mut input = div()
            .id("composer")
            .drag_over::<ExternalPaths>(move |d, _, _, _| highlight(d))
            .drag_over::<std::path::PathBuf>(move |d, _, _, _| highlight(d))
            .on_drop(cx.listener(move |app, path: &std::path::PathBuf, _, _| {
                app.send_to(tab, NativeInput::AttachFiles(vec![path.clone()]));
            }))
            .when(
                viewport.active && s.palette.is_none() && s.panel.is_none(),
                |d| d.track_focus(focus),
            )
            .role(Role::TextInput)
            .aria_label("Message")
            .on_click(cx.listener(move |app, _, w, cx| app.focus_composer(tab, w, cx)))
            .aria_value(s.composer.clone())
            .cursor_text()
            .flex()
            .flex_col()
            .rounded(px(22.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.selected)
            .text_color(colors.selected_ink)
            .px_2()
            .py(px(10.))
            .gap_2()
            .when(short, |d| d.py(px(6.)).gap_1().rounded(px(16.)));

        if viewport.active
            && let Some(goal) = &s.goal
        {
            input = input.child(objectives::goal(goal, colors, true));
        }
        let tools = toolbar::actions(s, editor, colors, &viewport, cx);
        let mut strip = div()
            .id("attachments")
            .max_h(viewport.attachment_limit())
            .overflow_y_scroll()
            .flex()
            .flex_col();
        let mut image_index = 0;
        for (i, (name, path, image)) in s.attachments.iter().enumerate() {
            let label = name.clone();
            let caption = path.as_deref().filter(|_| *image).map_or_else(
                || name.clone(),
                |path| crate::images::caption(path, image_index),
            );
            image_index += usize::from(*image);
            strip = strip.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when_some(path.clone().filter(|_| *image), |d, p| {
                        d.child(crate::images::thumbnail(("attachment", i), p, 42.).w(px(42.)))
                    })
                    .child(div().flex_1().min_w_0().truncate().child(caption))
                    .child(control(("remove-image", i), "Remove").on_click(cx.listener(
                        move |app, _, _, _| {
                            app.send(NativeInput::RemoveAttachment(i, label.clone()))
                        },
                    ))),
            );
        }
        if !s.attachments.is_empty() {
            input = input.child(strip);
        }
        input = input.child(crate::composer::field(
            s, colors, accent, &viewport, editor, window, cx,
        ));
        let composer = div()
            .relative()
            .w_full()
            .flex_none()
            .flex()
            .flex_col()
            .child(input.child(tools).when(!s.queued.is_empty(), |d| {
                d.shadow(vec![
                    BoxShadow::new(px(0.), px(2.), black().opacity(0.06)).blur_radius(px(18.)),
                ])
            }))
            .when(
                viewport.active
                    && !s.mentions.is_empty()
                    && editor.composition.is_none()
                    && editor.switcher.is_none(),
                |d| {
                    d.child(mentions::popup(
                        frame.clone(),
                        colors,
                        &viewport,
                        window,
                        cx,
                    ))
                },
            );
        let composer = queue::stack(frame.clone(), composer, colors, &viewport, window, cx);

        footer = footer.child(reveal.wrap(composer, viewport.active));
    }

    div()
        .on_drop(cx.listener(move |app, paths: &ExternalPaths, _, _| {
            app.send_to(tab, NativeInput::AttachFiles(paths.paths().to_vec()));
        }))
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .bg(bg)
        .text_color(ink)
        .child(timeline)
        .child(
            // Keep the side margins constant when the arrow appears, even
            // with the sidebar open or a multiline draft in the composer.
            div()
                .flex()
                .flex_none()
                .items_end()
                .w_full()
                .pb_3()
                .pl(px(GUTTER + history::scrollbar::WIDTH))
                .pr(px(history::scrollbar::WIDTH))
                .when(short, |d| d.pb_2())
                .when(width < px(316.), |d| d.pl(px(12.)))
                .child(footer)
                .child(history::jump_gutter(scroll, colors, cx)),
        )
        .when(!s.messages.is_empty(), |d| {
            d.child(history::scrollbar::view(
                &s.thread_id,
                scroll,
                &history.last_scroll,
                colors,
                window,
                cx,
            ))
        })
}

fn scrollbar(scroll: UniformListScrollHandle, viewport: Pixels, ink: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let handle = &scroll.0.borrow().base_handle;
            let overflow = handle.max_offset().y;
            if overflow <= px(0.) {
                return;
            }
            let progress = (-handle.offset().y / overflow).clamp(0., 1.);
            let track = bounds.size.height;
            let height = (track * (viewport / (viewport + overflow))).max(px(20.));
            let origin = bounds.origin + point(px(0.), (track - height) * progress);
            let thumb = Bounds::new(origin, size(bounds.size.width, height));
            window.paint_quad(fill(thumb, ink.opacity(0.62)).corner_radii(px(2.)));
        },
    )
    .absolute()
    .top(px(12.))
    .bottom(px(12.))
    .right(px(4.))
    .w(px(4.))
}
