//! Application-level menu and shortcuts that must work regardless of focus.
use gpui::{App, KeyBinding, Menu, MenuItem, actions};

actions!(flash, [OpenFolder, Quit]);

/// Without a bound action Cmd-Q reaches the workspace key handler, which
/// forwards it to the thread as ordinary input and swallows it.
pub(crate) fn install(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            KeyBinding::new("cmd-o", OpenFolder, None),
            KeyBinding::new("cmd-q", Quit, None),
        ]);
    } else {
        cx.bind_keys([KeyBinding::new("ctrl-o", OpenFolder, None)]);
    }
    refresh(cx);
}

// Bindings must exist first: the menu reads its key equivalents from them.
pub(crate) fn refresh(cx: &App) {
    let mut items = Vec::new();
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    crate::updates::menu(&mut items, cx);
    items.push(MenuItem::action("Quit Roder Flash", Quit));
    cx.set_menus([
        Menu::new("Roder Flash").items(items),
        Menu::new("File").items([MenuItem::action("Open Folder…", OpenFolder)]),
    ]);
}
