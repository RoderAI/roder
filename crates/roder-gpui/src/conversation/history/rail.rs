//! One hit target for the whole transcript, with a paint cost bounded by
//! viewport height. The preview reads only the hovered turn.
use crate::{theme::ChromeColors, typography, workspace::Workspace};
use gpui::{prelude::*, *};
use roder_tui::NativeViewState;
use std::{cell::Cell, sync::Arc};

#[derive(Clone, Copy)]
struct Track {
    first: f32,
    span: f32,
    ticks: usize,
    turns: usize,
}

impl Track {
    fn new(height: f32, turns: usize) -> Self {
        let usable = (height - 12.).max(0.);
        let ticks = turns.min(1 + (usable / 8.) as usize);
        let span = usable.min(turns.saturating_sub(1) as f32 * 8.);
        Self {
            first: (height - span) * 0.5,
            span,
            ticks,
            turns,
        }
    }

    fn at(self, y: f32) -> usize {
        let progress = ((y - self.first) / self.span.max(1.)).clamp(0., 1.);
        (progress * self.turns.saturating_sub(1) as f32).round() as usize
    }

    fn tick(self, turn: usize) -> usize {
        let ratio = turn as f32 / self.turns.saturating_sub(1).max(1) as f32;
        (ratio * self.ticks.saturating_sub(1) as f32).round() as usize
    }

    fn y(self, tick: usize) -> f32 {
        self.first + self.span * tick as f32 / self.ticks.saturating_sub(1).max(1) as f32
    }

    fn card_top(self, index: usize, height: f32) -> f32 {
        let available = self.first * 2. + self.span;
        (self.y(self.tick(index)) - height / 2.).clamp(0., (available - height).max(0.))
    }
}

fn current(turns: &[usize], scroll: &ListState) -> usize {
    if scroll.is_following_tail() {
        turns.len().saturating_sub(1)
    } else {
        let top = scroll.logical_scroll_top().item_ix;
        turns
            .partition_point(|&start| start <= top)
            .saturating_sub(1)
    }
}

#[derive(Default)]
struct Hover {
    bounds: Cell<Bounds<Pixels>>,
    turn: Option<usize>,
    prepended: usize,
    wheel: f32,
}

impl Hover {
    fn at(&self, y: Pixels, count: usize) -> usize {
        let b = self.bounds.get();
        Track::new(b.size.height.into(), count).at((y - b.top()).into())
    }

    fn selected(&self, count: usize, prepended: usize) -> Option<usize> {
        // A page and a new user turn may arrive together. Only the inserted
        // prompts above the old first row affect the hovered turn.
        let shift = prepended.checked_sub(self.prepended)?;
        self.turn.map(|i| i + shift).filter(|&i| i < count)
    }

    fn select(
        &mut self,
        turn: Option<usize>,
        count: usize,
        prepended: usize,
        cx: &mut Context<Self>,
    ) {
        if self.selected(count, prepended) != turn {
            cx.notify();
        }
        self.prepended = prepended;
        self.turn = turn;
    }
}

pub(super) fn view(
    frame: Arc<NativeViewState>,
    viewport: &super::Viewport<'_>,
    colors: ChromeColors,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> impl IntoElement + use<> {
    let tab = viewport.tab;
    let history = viewport.history;
    let scroll = viewport.scroll;
    let turns = history.turns.clone();
    let count = turns.len();
    // The hover card and its ticks share the space below the sidebar handle.
    let parent = div().absolute().inset_0().top(viewport.rail_inset);
    if count < 2 {
        return parent;
    }
    let key = SharedString::from(format!("turn-rail-{}", frame.thread_id));
    let state = window.use_keyed_state(key, cx, |_, _| Hover::default());
    let prepended = history.prepended_turns;
    let hovered = state.read(cx).selected(count, prepended);
    let target = history.targeted_turn();
    let active = target.unwrap_or_else(|| current(&turns, scroll));
    let selected = hovered.unwrap_or(active);
    let caption = if frame.older_history {
        format!("Turn {} of {count} loaded", selected + 1)
    } else {
        format!("Turn {} of {count}", selected + 1)
    };
    let parent = parent.when_some(hovered, |parent, index| {
        let height = f32::from(state.read(cx).bounds.get().size.height);
        let track = Track::new(height, count);
        parent.child(preview(
            &frame,
            history,
            index,
            caption.clone(),
            track,
            colors,
        ))
    });
    let measured = state.clone();
    let pointer = state.clone();
    let leave = state.clone();
    let wheel = state.clone();
    let list = scroll.clone();
    let starts = turns.clone();
    let adjust = |direction: isize| {
        let owner = cx.weak_entity();
        let turns = turns.clone();
        let state = state.clone();
        move |_: Option<&gpui::accesskit::ActionData>, _: &mut Window, cx: &mut App| {
            let index = selected.saturating_add_signed(direction).min(count - 1);
            state.update(cx, |state, cx| state.select(None, count, prepended, cx));
            let _ = owner.update(cx, |app, cx| app.jump_to_message(tab, turns[index], cx));
        }
    };
    parent.child(
        div()
            .id("turn-rail")
            .role(Role::Slider)
            .aria_label("Jump to turn")
            .aria_description("Hover to preview, scroll to move by turn, click to jump")
            .aria_orientation(Orientation::Vertical)
            .on_a11y_action(AccessibleAction::Increment, adjust(1))
            .on_a11y_action(AccessibleAction::Decrement, adjust(-1))
            .aria_value(caption)
            .aria_numeric_value((selected + 1) as f64)
            .aria_min_numeric_value(1.)
            .aria_max_numeric_value(count as f64)
            .aria_numeric_value_step(1.)
            .absolute()
            .left(px(8.))
            .w(px(20.))
            .top_0()
            .bottom_0()
            .cursor_pointer()
            .child(
                canvas(
                    move |bounds, _, cx| measured.read(cx).bounds.set(bounds),
                    move |bounds, _, window, _| {
                        let track = Track::new(bounds.size.height.into(), count);
                        let here = track.tick(target.unwrap_or_else(|| current(&starts, &list)));
                        let highlight = hovered.map(|i| track.tick(i)).unwrap_or(here);
                        for i in 0..track.ticks {
                            let (width, strength) = if i == highlight {
                                (14., 1.)
                            } else if i == here {
                                (11., 0.72)
                            } else if i.abs_diff(highlight) <= 2 {
                                (8., 0.32)
                            } else {
                                (4., 0.25)
                            };
                            let origin = bounds.origin + point(px(0.), px(track.y(i).round() - 1.));
                            let bar = Bounds::new(origin, size(px(width), px(2.)));
                            window.paint_quad(
                                fill(bar, colors.ink.opacity(strength)).corner_radii(px(1.)),
                            );
                        }
                    },
                )
                .size_full(),
            )
            .on_mouse_move(move |e, _, cx| {
                let turn = pointer.read(cx).at(e.position.y, count);
                pointer.update(cx, |state, cx| {
                    state.wheel = 0.;
                    state.select(Some(turn), count, prepended, cx);
                });
            })
            .on_hover(move |inside, _, cx| {
                if !*inside {
                    leave.update(cx, |state, cx| state.select(None, count, prepended, cx));
                }
            })
            .on_scroll(move |e, _, cx| {
                // Dense histories can contain more turns than physical pixels.
                // Wheel steps let the pointer reach the turns between ticks.
                wheel.update(cx, |state, cx| {
                    let turn = state
                        .selected(count, prepended)
                        .unwrap_or_else(|| state.at(e.position.y, count));
                    state.wheel -= e.delta.pixel_delta(px(24.)).y / px(24.);
                    let step = state.wheel.trunc() as isize;
                    state.wheel -= step as f32;
                    state.select(
                        Some(turn.saturating_add_signed(step).min(count - 1)),
                        count,
                        prepended,
                        cx,
                    );
                });
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
            .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                let index = hovered.unwrap_or_else(|| state.read(cx).at(e.position().y, count));
                state.update(cx, |state, cx| state.select(None, count, prepended, cx));
                app.jump_to_message(tab, turns[index], cx);
                cx.stop_propagation();
            })),
    )
}

fn preview(
    frame: &NativeViewState,
    history: &crate::workspace::History,
    index: usize,
    caption: String,
    track: Track,
    colors: ChromeColors,
) -> Div {
    let start = history.rows[history.turns[index]].source();
    let end = history
        .turns
        .get(index + 1)
        .map(|&i| history.rows[i].source())
        .unwrap_or(frame.messages.len());
    let message = &frame.messages[start];
    let mut prompt = brief(&message.text, false);
    if prompt.is_empty() {
        prompt = if message.images.is_empty() {
            "Message"
        } else {
            "Image"
        }
        .into();
    }
    let reply = frame.messages[start + 1..end]
        .iter()
        .rev()
        .take(16)
        .find(|m| m.role == "Roder" && !m.text.is_empty())
        .map(|m| brief(&m.text, true))
        .filter(|s| !s.is_empty());
    let height = if reply.is_some() { 88. } else { 54. };
    div()
        .absolute()
        .left(px(28.))
        .right(px(20.))
        .max_w(px(280.))
        .top(px(track.card_top(index, height)))
        .max_h_full()
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(px(3.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(10.))
        .border_1()
        .border_color(colors.border)
        .shadow_lg()
        .bg(colors.panel.blend(colors.ink.opacity(0.04)))
        .text_color(colors.ink)
        .text_size(px(typography::UI))
        .line_height(px(16.))
        .child(
            div()
                .text_size(px(typography::SMALL))
                .text_color(colors.muted)
                .child(caption),
        )
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(prompt),
        )
        .when_some(reply, |d, reply| {
            d.child(div().line_clamp(2).text_color(colors.muted).child(reply))
        })
}

fn brief(text: &str, markdown: bool) -> String {
    use pulldown_cmark::{Event, Parser, TagEnd};
    // Bound work even for extremely long lines or history full of whitespace.
    let mut chars = text.chars();
    let part: String = chars.by_ref().take(240).collect();
    let plain = if markdown {
        let mut plain = String::new();
        for event in Parser::new(&part) {
            match event {
                Event::Text(s) | Event::Code(s) => plain.push_str(&s),
                Event::SoftBreak
                | Event::HardBreak
                | Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item) => {
                    plain.push(' ')
                }
                _ => {}
            }
        }
        plain
    } else {
        part
    };
    let mut result = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if !result.is_empty() && chars.next().is_some() {
        result.push('…');
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{Hover, Track, brief, current};
    use gpui::{FollowMode, ListAlignment, ListOffset, ListState, px};

    #[test]
    fn large_threads_sample_only_visible_ticks_and_reach_both_ends() {
        let dense = Track::new(512., 100_000);
        assert_eq!(dense.ticks, 63);
        assert_eq!(dense.at(-10.), 0);
        assert_eq!(dense.at(520.), 99_999);
        assert_eq!(dense.tick(99_999), dense.ticks - 1);
        assert_eq!(dense.card_top(0, 88.), 0.);
        assert_eq!(dense.card_top(99_999, 88.), 424.);
        assert_eq!(Track::new(20., 2).card_top(1, 84.), 0.);
        let sparse = Track::new(512., 18);
        assert_eq!(sparse.y(1) - sparse.y(0), 8.);
        for i in 0..18 {
            assert_eq!(sparse.at(sparse.y(sparse.tick(i))), i);
        }
    }

    #[test]
    fn active_tick_follows_the_user_prompt_above_the_visible_message() {
        let list = ListState::new(20, ListAlignment::Top, px(10.));
        let starts = [1, 6, 10, 17];
        assert_eq!(current(&starts, &list), 0);
        list.scroll_to(ListOffset {
            item_ix: 9,
            offset_in_item: px(16.),
        });
        assert_eq!(current(&starts, &list), 1);
        list.set_follow_mode(FollowMode::Tail);
        assert_eq!(current(&starts, &list), 3);
    }

    #[test]
    fn preview_survives_prepending_history_and_ignores_appended_turns() {
        let state = Hover {
            turn: Some(3),
            prepended: 30,
            ..Default::default()
        };
        assert_eq!(state.selected(30, 50), Some(23));
        assert_eq!(state.selected(31, 50), Some(23));
        assert_eq!(state.selected(11, 30), Some(3));
        assert_eq!(state.selected(2, 0), None);
    }

    #[test]
    fn previews_are_plain_and_bounded_on_unicode_boundaries() {
        assert_eq!(
            brief("Can you\n  inspect **this**?", false),
            "Can you inspect **this**?"
        );
        assert_eq!(
            brief("**Done**.\n\nSee [changes](url) and `test`.", true),
            "Done. See changes and test."
        );
        let summary = brief(&"🦦".repeat(5000), false);
        assert_eq!(summary.chars().count(), 241);
        assert!(summary.ends_with('…'));
    }
}
