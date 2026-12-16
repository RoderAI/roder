//! Application-level menu and shortcuts that must work regardless of focus.
use gpui::{App, Global, KeyBinding, Menu, MenuItem, actions};

actions!(flash, [OpenFolder, OpenSettings, Quit, ToggleFps]);

pub(crate) struct ShowFps;
impl Global for ShowFps {}

/// Without a bound action Cmd-Q reaches the workspace key handler, which
/// forwards it to the thread as ordinary input and swallows it.
pub(crate) fn install(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| crate::shutdown::quit(cx));
    cx.on_action(|_: &ToggleFps, cx| {
        if cx.has_global::<ShowFps>() {
            cx.remove_global::<ShowFps>();
        } else {
            cx.set_global(ShowFps);
        }
        refresh(cx);
        cx.refresh_windows();
    });
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            KeyBinding::new("cmd-o", OpenFolder, None),
            KeyBinding::new("cmd-,", OpenSettings, None),
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-shift-f", ToggleFps, None),
        ]);
    } else {
        cx.bind_keys([
            KeyBinding::new("ctrl-q", Quit, None),
            KeyBinding::new("ctrl-o", OpenFolder, None),
            KeyBinding::new("ctrl-,", OpenSettings, None),
            KeyBinding::new("ctrl-shift-f", ToggleFps, None),
        ]);
    }
    refresh(cx);
}

// Bindings must exist first: the menu reads its key equivalents from them.
pub(crate) fn refresh(cx: &App) {
    let mut items = vec![
        MenuItem::action("Settings…", OpenSettings),
        MenuItem::separator(),
    ];
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    crate::updates::menu(&mut items, cx);
    items.push(MenuItem::action("Quit Roder Flash", Quit));
    cx.set_menus([
        Menu::new("Roder Flash").items(items),
        Menu::new("File").items([MenuItem::action("Open Folder…", OpenFolder)]),
        Menu::new("View").items([
            MenuItem::action("Show FPS Counter", ToggleFps).checked(cx.has_global::<ShowFps>())
        ]),
    ]);
}
