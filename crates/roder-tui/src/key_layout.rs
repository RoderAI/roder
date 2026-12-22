//! Makes Ctrl shortcuts work when a non-Latin keyboard layout is active.
//!
//! With enhanced keyboard reporting, a terminal reports Ctrl+C typed on a
//! Russian layout as Ctrl+С (Cyrillic). It also sends the key's position on a
//! Latin layout, but crossterm discards that, so this maps each letter back to
//! the Latin key it shares.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const LATIN: &str = "qwertyuiopasdfghjklzxcvbnm";

/// Letters in the key order of [`LATIN`]. A space marks a key that types no
/// letter of its own.
const LAYOUTS: [&str; 7] = [
    // Russian, then the Ukrainian and Belarusian letters that differ.
    "йцукенгшщзфывапролдячсмить",
    "        ў  і              ",
    // Greek
    " ςερτυθιοπασδφγηξκλζχψωβνμ",
    // Hebrew
    "  קראטוןםפשדגכעיחלךזסבהנמצ",
    // Arabic
    "ضصثقفغعهخحشسيبلاتنمئءؤر ىة",
    // Korean
    "ㅂㅈㄷㄱㅅㅛㅕㅑㅐㅔㅁㄴㅇㄹㅎㅗㅓㅏㅣㅋㅌㅊㅍㅠㅜㅡ",
    // Thai
    "\u{e46}\u{e44}\u{e33}\u{e1e}\u{e30}\u{e31}\u{e35}\u{e23}\u{e19}\u{e22}\
     \u{e1f}\u{e2b}\u{e01}\u{e14}\u{e40}\u{e49}\u{e48}\u{e32}\u{e2a}\
     \u{e1c}\u{e1b}\u{e41}\u{e2d}\u{e34}\u{e37}\u{e17}",
];

/// The same key press with a Ctrl+letter chord named by its Latin key. Plain
/// typing is never changed, nor is Ctrl+Alt, which AltGr uses to type text.
pub fn latin_shortcut(mut key: KeyEvent) -> KeyEvent {
    if let KeyCode::Char(letter) = key.code
        && key.modifiers.contains(KeyModifiers::CONTROL)
        && !key.modifiers.contains(KeyModifiers::ALT)
        && let Some(latin) = latin_key(letter)
    {
        key.code = KeyCode::Char(latin);
    }
    key
}

fn latin_key(letter: char) -> Option<char> {
    if letter.is_ascii() {
        return None;
    }
    let lower = letter.to_lowercase().next()?;
    let latin = LAYOUTS.iter().find_map(|layout| {
        let position = layout.chars().position(|key| key == lower)?;
        LATIN.chars().nth(position)
    })?;
    Some(if lower == letter {
        latin
    } else {
        latin.to_ascii_uppercase()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_layout_covers_the_latin_keys_in_order() {
        for layout in LAYOUTS {
            assert_eq!(layout.chars().count(), LATIN.len(), "{layout}");
        }
    }

    #[test]
    fn ctrl_c_and_ctrl_d_work_on_every_layout() {
        for (c, d) in [
            ('с', 'в'),
            ('ψ', 'δ'),
            ('ב', 'ג'),
            ('ؤ', 'ي'),
            ('ㅊ', 'ㅇ'),
            ('แ', 'ก'),
        ] {
            for (typed, latin) in [(c, 'c'), (d, 'd')] {
                let key = KeyEvent::new(KeyCode::Char(typed), KeyModifiers::CONTROL);
                assert_eq!(latin_shortcut(key).code, KeyCode::Char(latin), "{typed}");
            }
        }
        let shifted = KeyEvent::new(
            KeyCode::Char('С'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        );
        assert_eq!(latin_shortcut(shifted).code, KeyCode::Char('C'));
    }

    #[test]
    fn typing_and_latin_layouts_are_unchanged() {
        for (letter, modifiers) in [
            ('с', KeyModifiers::NONE),
            ('С', KeyModifiers::SHIFT),
            ('с', KeyModifiers::CONTROL | KeyModifiers::ALT),
            ('c', KeyModifiers::CONTROL),
            ('é', KeyModifiers::CONTROL),
        ] {
            let key = KeyEvent::new(KeyCode::Char(letter), modifiers);
            assert_eq!(latin_shortcut(key), key);
        }
    }
}
