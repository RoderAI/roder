use super::{Phase, Updater};
use crate::theme::ChromeColors;
use gpui::{Animation, AnimationExt, App, Div, div, prelude::*, px, relative};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Progress {
    Background,
    Checking,
    Downloading(u8),
    Verifying,
    Installing,
    Reloading,
}

impl Progress {
    pub(super) fn label(self) -> String {
        match self {
            Self::Background | Self::Checking => "Checking for Updates…".into(),
            Self::Downloading(percent) => format!("Downloading Flash · {percent}%"),
            Self::Verifying => "Verifying Flash…".into(),
            Self::Installing => "Installing Flash…".into(),
            Self::Reloading => "Reloading Flash…".into(),
        }
    }
}

pub(crate) fn panel(colors: ChromeColors, cx: &App) -> Option<Div> {
    let Phase::Working(progress) = cx.try_global::<Updater>()?.phase else {
        return None;
    };
    if progress == Progress::Background {
        return None;
    }
    let fill = div().h_full().rounded_full().bg(colors.ink);
    let track = div()
        .relative()
        .w_full()
        .h(px(4.))
        .rounded_full()
        .overflow_hidden()
        .bg(colors.border);
    let track = match progress {
        Progress::Downloading(percent) => track.child(fill.w(relative(f32::from(percent) / 100.))),
        _ => track.child(fill.absolute().w(relative(0.32)).with_animation(
            "flash-update-progress",
            Animation::new(Duration::from_millis(1600)).repeat(),
            |bar, t| bar.left(relative(0.34 * (1. - (t * std::f32::consts::TAU).cos()))),
        )),
    };
    let panel = div()
        .absolute()
        .right_3()
        .top_3()
        .w(px(248.))
        .max_w(relative(0.9))
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded_lg()
        .shadow_md()
        .border_1()
        .border_color(colors.border)
        .bg(colors.panel)
        .text_color(colors.ink)
        .text_size(px(crate::typography::UI))
        .child(progress.label())
        .child(track);
    Some(if progress == Progress::Reloading {
        div().absolute().inset_0().occlude().child(panel)
    } else {
        panel
    })
}
