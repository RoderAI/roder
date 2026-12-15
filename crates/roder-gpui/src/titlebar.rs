mod material;
pub(crate) use material::{Material, group_stops, vertical};

use crate::{
    icons::{Icon, Tip},
    theme::ChromeColors,
};
use gpui::{prelude::*, *};

pub(crate) const HEIGHT: f32 = 48.;
pub(crate) const GROUP_HEIGHT: f32 = 36.;
const TRAFFIC_LIGHT_TOP: f32 = 17.;
const TRAFFIC_LIGHT_LEFT: f32 = 12.;

pub(crate) fn options() -> TitlebarOptions {
    TitlebarOptions {
        title: Some("Roder Flash".into()),
        appears_transparent: cfg!(target_os = "macos"),
        traffic_light_position: cfg!(target_os = "macos")
            .then(|| point(px(TRAFFIC_LIGHT_LEFT), px(TRAFFIC_LIGHT_TOP))),
    }
}

pub(crate) fn leading_inset(fullscreen: bool) -> f32 {
    if cfg!(target_os = "macos") && !fullscreen {
        84.
    } else {
        8.
    }
}

// On X11 and some Wayland compositors the desktop already draws a frame.
// Use the negotiated mode, which can differ from the requested decoration.
fn client_frame(window: &Window) -> Option<Tiling> {
    if cfg!(target_os = "linux")
        && !window.is_fullscreen()
        && let Decorations::Client { tiling } = window.window_decorations()
    {
        Some(tiling)
    } else {
        None
    }
}

const BUTTON_SIZE: f32 = 32.;

#[derive(Default)]
pub(crate) struct Controls {
    pub width: Pixels,
    pub left: Option<Div>,
    pub right: Option<Div>,
}

pub(crate) fn controls(window: &Window, colors: ChromeColors, cx: &App) -> Controls {
    let Some(layout) = cx
        .button_layout()
        .filter(|_| client_frame(window).is_some())
    else {
        return Controls::default();
    };
    let capabilities = window.window_controls();
    let mut width = px(0.);
    let mut group = |buttons: [Option<WindowButton>; MAX_BUTTONS_PER_SIDE], left: bool| {
        let buttons = buttons.into_iter().flatten().filter(|button| match button {
            WindowButton::Minimize => capabilities.minimize && window.is_minimizable(),
            WindowButton::Maximize => capabilities.maximize && window.is_resizable(),
            WindowButton::Close => true,
        });
        let mut row = div()
            .flex()
            .flex_none()
            .items_center()
            .border_color(colors.border);
        let mut count = 0;
        for button in buttons {
            row = row.child(window_button(button, window.is_maximized(), colors));
            count += 1;
        }
        if count == 0 {
            return None;
        }
        // Account for the 4px toolbar gap, 1px separator and 8px padding.
        width += px(13. + BUTTON_SIZE * count as f32);
        Some(if left {
            row.pr(px(8.)).border_r_1()
        } else {
            row.pl(px(8.)).border_l_1()
        })
    };
    Controls {
        left: group(layout.left, true),
        right: group(layout.right, false),
        width,
    }
}

fn window_button(button: WindowButton, maximized: bool, colors: ChromeColors) -> Stateful<Div> {
    let (icon, label) = match button {
        WindowButton::Minimize => (Icon::Minimize, "Minimize window"),
        WindowButton::Maximize if maximized => (Icon::RestoreWindow, "Restore window"),
        WindowButton::Maximize => (Icon::Maximize, "Maximize window"),
        WindowButton::Close => (Icon::Close, "Close window"),
    };
    let hover = if button == WindowButton::Close {
        rgba(0xe550503f)
    } else {
        colors.selected
    };
    div()
        .id((ElementId::from("window"), button.id()))
        .role(Role::Button)
        .aria_label(label)
        .size(px(BUTTON_SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(move |d| d.bg(hover))
        .tooltip(move |_, cx| cx.new(|_| Tip(label.into(), colors)).into())
        .child(icon.draw(colors.ink))
        .on_click(move |_, window, _| match button {
            WindowButton::Minimize => window.minimize_window(),
            WindowButton::Maximize => window.zoom_window(),
            WindowButton::Close => window.remove_window(),
        })
}

pub(crate) fn drag_area<T: InteractiveElement + FluentBuilder>(area: T, window: &Window) -> T {
    if client_frame(window).is_none() {
        return area;
    }
    let controls = window.window_controls();
    let zoom = controls.maximize && window.is_resizable();
    area.on_mouse_down(MouseButton::Left, move |event, window, _| {
        if event.click_count == 2 && zoom {
            window.zoom_window();
        } else {
            window.start_window_move();
        }
    })
    .when(controls.window_menu, |area| {
        area.on_mouse_down(MouseButton::Right, |event, window, _| {
            window.show_window_menu(event.position);
        })
    })
}

pub(crate) fn resize_edges(window: &Window) -> Vec<Div> {
    use CursorStyle::*;
    use ResizeEdge::*;
    let Some(t) = client_frame(window) else {
        return Vec::new();
    };
    if !window.is_resizable() || window.is_maximized() {
        return Vec::new();
    }
    let edge = |direction, cursor| {
        div().absolute().occlude().cursor(cursor).on_mouse_down(
            MouseButton::Left,
            move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(direction);
            },
        )
    };
    let mut edges = Vec::with_capacity(8);
    let horizontal = |dir| edge(dir, ResizeUpDown).left_0().right_0().h(px(4.));
    let vertical = |dir| edge(dir, ResizeLeftRight).top_0().bottom_0().w(px(4.));
    if !t.top {
        edges.push(horizontal(Top).top_0());
    }
    if !t.bottom {
        edges.push(horizontal(Bottom).bottom_0());
    }
    if !t.left {
        edges.push(vertical(Left).left_0());
    }
    if !t.right {
        edges.push(vertical(Right).right_0());
    }
    // Register the corners last so their hitboxes take priority over the edges.
    let diagonal = |dir| edge(dir, ResizeUpLeftDownRight).size(px(8.));
    let opposite = |dir| edge(dir, ResizeUpRightDownLeft).size(px(8.));
    if !t.top && !t.left {
        edges.push(diagonal(TopLeft).top_0().left_0());
    }
    if !t.top && !t.right {
        edges.push(opposite(TopRight).top_0().right_0());
    }
    if !t.bottom && !t.left {
        edges.push(opposite(BottomLeft).bottom_0().left_0());
    }
    if !t.bottom && !t.right {
        edges.push(diagonal(BottomRight).bottom_0().right_0());
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::{HEIGHT, TRAFFIC_LIGHT_LEFT, leading_inset, options, px};

    #[test]
    fn native_controls_share_the_tab_row_on_macos() {
        let options = options();
        assert_eq!(options.appears_transparent, cfg!(target_os = "macos"));
        if cfg!(target_os = "macos") {
            let position = options.traffic_light_position.unwrap();
            assert_eq!(position.y, px((HEIGHT - 14.) / 2.));
            assert!(leading_inset(false) > TRAFFIC_LIGHT_LEFT + 3. * 20.);
        } else {
            assert!(options.traffic_light_position.is_none());
        }
    }

    #[test]
    fn fullscreen_does_not_reserve_space_for_hidden_controls() {
        assert_eq!(leading_inset(true), 8.);
    }
}
