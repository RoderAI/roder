use super::*;
use crate::conversation::Viewport;
use crate::theme::ChromeColors;

pub(super) const HEADER: f32 = 34.;

impl Workspace {
    pub(in crate::workspace) fn pane_grid(
        &self,
        project: &Project,
        sidebar: &sidebar::Sidebar,
        focus: &FocusHandle,
        (chrome, ground): (ChromeColors, Rgba),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let size = window.viewport_size();
        let peek = self.can_peek();
        let left = if sidebar.overlay {
            px(0.)
        } else {
            sidebar.visible
        };
        let top = px(crate::titlebar::HEIGHT);
        let area = Bounds::new(
            point(left, top),
            gpui::size(size.width - left, size.height - top),
        );
        let single = Layout::Leaf(self.active);
        let layout = if project.zoomed {
            &single
        } else {
            &project.panes
        };
        let (panes, dividers) = layout.geometry(area.size.width.into(), area.size.height.into());
        let split = project.is_split();
        let mut grid = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .overflow_hidden();
        for &(id, rect) in &panes {
            let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
                continue;
            };
            let active = self.active == id;
            let handle = peek && rect.x == 0. && rect.y == 0.;
            let colors = tab
                .frame
                .as_deref()
                .map_or(chrome, |f| ChromeColors::new(Some(f)));
            let border = if split { 1. } else { 0. };
            let header = if split { HEADER } else { 0. };
            let home = project.home.owns(tab);
            let wide = rect.width >= 820.;
            let rail = if home && wide { 320. } else { 0. };
            let stack = if home && !wide {
                (rect.height * 0.36).min(310.)
            } else {
                0.
            };
            let view = window.with_id(("pane-view", id), |window| {
                let field = if active {
                    focus.clone()
                } else {
                    window
                        .use_state(cx, |_, cx| cx.focus_handle())
                        .read(cx)
                        .clone()
                };
                let viewport = Viewport {
                    scroll: &tab.chat_scroll,
                    history: &tab.history,
                    rail_inset: px(if handle && !split {
                        sidebar::Peek::RAIL_INSET
                    } else {
                        0.
                    }),
                    width: px((rect.width - rail - 2. * border).max(0.)),
                    height: px((rect.height - stack - header - 2. * border).max(0.)),
                    split,
                    active,
                    tab: id,
                };
                self.pane_content(tab, viewport, &field, window, cx)
            });
            let pane = div()
                .id(("pane", id))
                .absolute()
                .left(px(rect.x))
                .top(px(rect.y))
                .w(px(rect.width))
                .h(px(rect.height))
                .flex()
                .flex_col()
                .overflow_hidden()
                .text_color(colors.ink)
                .when(split, |d| {
                    d.role(Role::Group)
                        .bg(ground)
                        .aria_label(format!("Pane · {}", tab.title()))
                        .rounded(px(9.))
                        .border_1()
                        .border_color(if active {
                            colors.border.blend(colors.ink.opacity(0.36))
                        } else {
                            colors.border
                        })
                        .child(self.pane_header(tab, project.zoomed, handle, colors, cx))
                })
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .when(home && wide, |d| d.flex_row())
                        .when(home && !wide, |d| {
                            d.child(
                                self.project_panel(
                                    project,
                                    tab,
                                    rect.width - 2. * border,
                                    colors,
                                    cx,
                                )
                                .h(px(stack))
                                .w_full(),
                            )
                        })
                        .child(
                            div()
                                .relative()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .min_h_0()
                                .child(view),
                        )
                        .when(home && wide, |d| {
                            d.child(
                                self.project_panel(project, tab, rail, colors, cx)
                                    .w(px(rail))
                                    .h_full(),
                            )
                        }),
                )
                .when(!active, |d| {
                    // Tab navigation can reach controls in a different pane
                    // without a mouse press. Keep focus on that control.
                    d.capture_key_down(cx.listener(move |app, _, _, cx| {
                        if app.active != id && app.pane_visible(id) {
                            app.select_thread(id);
                            app.persist();
                            cx.notify();
                        }
                    }))
                    .child(focus_on_press(id, cx))
                });
            grid = grid.child(pane);
        }
        let grid = self.with_dividers(grid, dividers, area, chrome, cx);
        let grid = self.with_row_drop(grid, project.id, panes.clone(), chrome, cx);
        if self.moving_pane.is_some() && split && !project.zoomed {
            grid.child(self.swap_overlay(panes, area, chrome, cx))
        } else {
            grid
        }
    }

    fn pane_content(
        &self,
        tab: &Tab,
        viewport: Viewport<'_>,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.id;
        if let Content::Terminal { view, .. } = &tab.content {
            if self.active == id
                && self.focus.is_focused(window)
                && self.switcher.is_none()
                && !self.compact_threads()
            {
                window.focus(&view.read(cx).focus.clone(), cx);
            }
            return view.clone().into_any_element();
        }
        if let Some(error) = &tab.error {
            return div()
                .p_4()
                .child(error.clone())
                .child(control("retry-ssh", "Reconnect").on_click(cx.listener(
                    move |app, _, w, cx| {
                        if let Some(t) = app.tabs.iter().find(|t| t.id == id) {
                            let (project, saved) = (t.project_id, t.saved.clone());
                            app.add(project, saved, w, cx);
                            app.remove(id);
                        }
                    },
                )))
                .into_any_element();
        }
        let Some(f) = &tab.frame else {
            // The split header already shows the loading state.
            if viewport.split {
                return div().into_any_element();
            }
            return div().p_4().child("Opening thread…").into_any_element();
        };
        if f.panel
            .as_ref()
            .is_some_and(|p| !p.confirmation && p.question_progress.is_none())
        {
            return crate::panels::panel(f, focus, cx).into_any_element();
        }
        if f.palette.is_some() && f.composer_picker().is_none() {
            return crate::motion::fade_in(
                crate::palette::panel(f.clone(), &tab.palette_scroll, focus, cx),
                "commands-enter",
            )
            .into_any_element();
        }
        let modal = viewport.active && f.composer_picker().is_some();
        let thread =
            crate::conversation::conversation(f.clone(), viewport, focus, self, window, cx)
                .relative();
        if f.panel.as_ref().is_some_and(|p| p.confirmation) {
            thread
                .child(crate::panels::confirmation(f, cx))
                .into_any_element()
        } else if modal {
            thread
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .id("dismiss-picker")
                        .on_click(cx.listener(move |app, _, _, _| {
                            app.send_to(id, NativeInput::ClosePicker)
                        })),
                )
                .into_any_element()
        } else {
            thread.into_any_element()
        }
    }
}

/// Register after the content so opaque children (e.g. the scrollbar) also
/// activate the pane. Occluding workspace overlays still take precedence.
fn focus_on_press(id: usize, cx: &Context<Workspace>) -> impl IntoElement + use<> {
    let owner = cx.weak_entity();
    canvas(
        |bounds, w, _| w.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hit, w, _| {
            w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| {
                if phase.capture() && hit.is_hovered_at(e.position, w) {
                    let _ = owner.update(cx, |app, cx| {
                        if app.active != id && app.pane_visible(id) {
                            app.activate(id, w, cx);
                            w.prevent_default();
                        }
                    });
                }
            });
        },
    )
    .absolute()
    .inset_0()
}
