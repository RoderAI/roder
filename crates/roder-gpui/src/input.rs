use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use gpui::{Keystroke, Modifiers};

pub fn modifiers(m: Modifiers) -> KeyModifiers {
    let mut flags = KeyModifiers::empty();
    flags.set(KeyModifiers::CONTROL, m.control);
    flags.set(KeyModifiers::ALT, m.alt);
    flags.set(KeyModifiers::SHIFT, m.shift);
    flags.set(KeyModifiers::SUPER, m.platform);
    flags
}

pub fn key(k: &Keystroke, kind: KeyEventKind) -> Option<Event> {
    let mods = modifiers(k.modifiers);
    let code = match k.key.as_str() {
        "enter" => KeyCode::Enter,
        "escape" => KeyCode::Esc,
        "backspace" => KeyCode::Backspace,
        "delete" => KeyCode::Delete,
        "insert" => KeyCode::Insert,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "tab" if k.modifiers.shift => KeyCode::BackTab,
        "tab" => KeyCode::Tab,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        "space" => KeyCode::Char(' '),
        s if s.strip_prefix('f').is_some_and(|n| n.parse::<u8>().is_ok()) => {
            KeyCode::F(s[1..].parse().ok()?)
        }
        s => {
            let text = if k.modifiers.control || k.modifiers.platform {
                s
            } else {
                k.key_char.as_deref().unwrap_or(s)
            };
            let mut chars = text.chars();
            let ch = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            KeyCode::Char(ch)
        }
    };
    Some(Event::Key(KeyEvent::new_with_kind(code, mods, kind)))
}

pub(crate) fn shortcut(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        mac
    } else {
        other
    }
}
