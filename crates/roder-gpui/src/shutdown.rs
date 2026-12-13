//! Allow the native controllers to hand off queued inputs before the process
//! exits. The daemon owns running turns, so we never wait for model output.
use gpui::{App, Global};
use std::time::Duration;
use tokio::sync::watch;

struct Controllers(watch::Sender<()>);
impl Global for Controllers {}

pub(crate) fn install(cx: &mut App) {
    let (controllers, _) = watch::channel(());
    cx.set_global(Controllers(controllers.clone()));

    // System termination skips our Quit action. GPUI limits this last chance
    // to finish pending handoffs to its own shutdown timeout.
    cx.on_app_quit(move |_| {
        let controllers = controllers.clone();
        async move { controllers.closed().await }
    })
    .detach();
    cx.on_window_closed(|cx, _| {
        if !cx.windows().is_empty() {
            return;
        }
        let controllers = cx.global::<Controllers>().0.clone();
        cx.spawn(async move |cx| {
            tokio::select! {
                _ = controllers.closed() => {}
                _ = cx.background_executor().timer(Duration::from_secs(5)) => {
                    eprintln!("Timed out waiting for Flash controllers to disconnect");
                }
            }
            cx.update(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            });
        })
        .detach();
    })
    .detach();
}

pub(crate) fn track_controller(cx: &App) -> watch::Receiver<()> {
    cx.global::<Controllers>().0.subscribe()
}

pub(crate) fn quit(cx: &mut App) {
    // Drop the windows first to disconnect the input senders. The last window
    // callback waits for all tab workers, including those in recently closed tabs.
    cx.defer(|cx| {
        let windows = cx.windows();
        if windows.is_empty() {
            cx.quit();
            return;
        }
        for handle in windows {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    });
}
