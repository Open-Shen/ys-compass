//! Keystrokes as the bytes a terminal sends for them.

use gpui_kit::Keystroke;

/// Should this keystroke go to the app instead of the program in the terminal?
///
/// Ctrl+Shift chords are Compass's, and Ctrl+Tab leaves the terminal.
pub(super) fn is_app_chord(keystroke: &Keystroke) -> bool {
    let modifiers = &keystroke.modifiers;
    modifiers.control && (modifiers.shift || keystroke.key == "tab")
}

/// How the program asked for the arrow keys (DECCKM).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CursorKeys {
    Normal,
    Application,
}

/// The bytes for `keystroke`, with the arrows in the form `cursor_keys` asks for.
pub(super) fn key_bytes(keystroke: &Keystroke, cursor_keys: CursorKeys) -> Option<Vec<u8>> {
    let modifiers = &keystroke.modifiers;
    let key = keystroke.key.as_str();
    let cursor = |code: u8| {
        if cursor_keys == CursorKeys::Application {
            vec![0x1b, b'O', code]
        } else {
            vec![0x1b, b'[', code]
        }
    };

    let special: &[u8] = match key {
        "enter" => b"\r",
        "escape" => b"\x1b",
        "backspace" if modifiers.control => b"\x08",
        "backspace" => b"\x7f",
        "tab" if modifiers.shift => b"\x1b[Z",
        "tab" => b"\t",
        "space" if modifiers.control => b"\0",
        "up" => return Some(cursor(b'A')),
        "down" => return Some(cursor(b'B')),
        "right" => return Some(cursor(b'C')),
        "left" => return Some(cursor(b'D')),
        "home" => b"\x1b[H",
        "end" => b"\x1b[F",
        "pageup" => b"\x1b[5~",
        "pagedown" => b"\x1b[6~",
        "insert" => b"\x1b[2~",
        "delete" => b"\x1b[3~",
        _ => &[],
    };

    if !special.is_empty() {
        return Some(special.to_vec());
    }

    // Windows reports AltGr as Ctrl+Alt, so a character it produced wins over the chord.
    if modifiers.control
        && modifiers.alt
        && let Some(typed) = &keystroke.key_char
    {
        return Some(typed.as_bytes().to_vec());
    }

    let mut chars = key.chars();
    let single = chars.next().filter(|_| chars.next().is_none());
    if modifiers.control
        && let Some(letter) = single
    {
        return control_byte(letter).map(|byte| vec![byte]);
    }

    let typed = keystroke.key_char.as_deref().or(single.map(|_| key))?;
    if modifiers.alt {
        return Some([b"\x1b", typed.as_bytes()].concat());
    }

    Some(typed.as_bytes().to_vec())
}

/// Pasted text as the terminal types it: control characters out, line ends as Enter.
///
/// Tab, CR and LF stay, so a pasted ESC or Ctrl+C can't act on the server.
pub(super) fn paste_text(text: &str) -> String {
    text.replace("\r\n", "\r")
        .chars()
        .filter(|character| !character.is_control() || matches!(character, '\t' | '\r' | '\n'))
        .map(|character| if character == '\n' { '\r' } else { character })
        .collect()
}

/// Ctrl+A is 0x01 through Ctrl+Z at 0x1a, then the five punctuation controls.
fn control_byte(key: char) -> Option<u8> {
    match key.to_ascii_lowercase() {
        letter @ 'a'..='z' => Some(letter as u8 - b'a' + 1),
        '[' => Some(0x1b),
        '\\' => Some(0x1c),
        ']' => Some(0x1d),
        '^' => Some(0x1e),
        '_' | '-' => Some(0x1f),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(keys: &'static str) -> Keystroke {
        let Ok(keystroke) = Keystroke::parse(keys) else {
            panic!("`{keys}` isn't a keystroke");
        };

        keystroke
    }

    fn bytes(keys: &'static str) -> Option<Vec<u8>> {
        key_bytes(&parse(keys), CursorKeys::Normal)
    }

    fn application(keys: &'static str) -> Option<Vec<u8>> {
        key_bytes(&parse(keys), CursorKeys::Application)
    }

    fn typed(key: &'static str, key_char: &str) -> Keystroke {
        Keystroke { key_char: Some(key_char.to_owned()), ..parse(key) }
    }

    #[test]
    fn ctrl_c_and_ctrl_u_send_the_bytes_the_stop_plan_relies_on() {
        assert_eq!(bytes("ctrl-c"), Some(vec![0x03]), "Ctrl+C");
        assert_eq!(bytes("ctrl-u"), Some(vec![0x15]), "Ctrl+U");
        assert_eq!(bytes("ctrl-d"), Some(vec![0x04]), "Ctrl+D");
        assert_eq!(bytes("ctrl-["), Some(vec![0x1b]), "Ctrl+[");
    }

    #[test]
    fn arrows_follow_the_application_cursor_mode() {
        assert_eq!(bytes("up"), Some(b"\x1b[A".to_vec()), "normal up");
        assert_eq!(bytes("left"), Some(b"\x1b[D".to_vec()), "normal left");
        assert_eq!(
            application("up"),
            Some(b"\x1bOA".to_vec()),
            "application up"
        );
        assert_eq!(
            application("right"),
            Some(b"\x1bOC".to_vec()),
            "application right"
        );
    }

    #[test]
    fn tab_completes_and_the_editing_keys_send_their_sequences() {
        assert_eq!(bytes("tab"), Some(b"\t".to_vec()), "tab");
        assert_eq!(bytes("shift-tab"), Some(b"\x1b[Z".to_vec()), "back tab");
        assert_eq!(bytes("enter"), Some(b"\r".to_vec()), "enter");
        assert_eq!(bytes("backspace"), Some(vec![0x7f]), "backspace");
        assert_eq!(bytes("delete"), Some(b"\x1b[3~".to_vec()), "delete");
        assert_eq!(bytes("escape"), Some(vec![0x1b]), "escape");
    }

    #[test]
    fn ctrl_space_sends_nul_and_ctrl_backspace_deletes_a_word() {
        assert_eq!(bytes("ctrl-space"), Some(vec![0x00]), "ctrl space");
        assert_eq!(bytes("ctrl-backspace"), Some(vec![0x08]), "ctrl backspace");
    }

    #[test]
    fn typed_text_sends_the_character_the_layout_produced() {
        assert_eq!(
            key_bytes(&typed("a", "a"), CursorKeys::Normal),
            Some(b"a".to_vec()),
            "a"
        );
        assert_eq!(
            key_bytes(&typed("shift-a", "A"), CursorKeys::Normal),
            Some(b"A".to_vec()),
            "A"
        );
        assert_eq!(
            key_bytes(&typed("2", "é"), CursorKeys::Normal),
            Some("é".as_bytes().to_vec()),
            "non-ASCII from the layout"
        );
        assert_eq!(
            key_bytes(&typed("alt-b", "b"), CursorKeys::Normal),
            Some(b"\x1bb".to_vec()),
            "Alt+B"
        );
        assert_eq!(bytes("f13"), None, "a key with no sequence sends nothing");
    }

    #[test]
    fn altgr_sends_the_character_its_layout_produced() {
        assert_eq!(
            key_bytes(&typed("ctrl-alt-q", "@"), CursorKeys::Normal),
            Some(b"@".to_vec()),
            "AltGr+Q on a German layout"
        );
        assert_eq!(
            bytes("ctrl-alt-q"),
            Some(vec![0x11]),
            "Ctrl+Alt+Q without a character"
        );
    }

    #[test]
    fn function_keys_send_nothing_so_the_app_still_gets_them() {
        assert_eq!(bytes("f4"), None, "F4");
        assert_eq!(bytes("alt-f4"), None, "Alt+F4");
    }

    #[test]
    fn a_paste_keeps_tabs_and_line_ends_but_drops_every_other_control() {
        assert_eq!(paste_text("help\tme"), "help\tme", "tab");
        assert_eq!(paste_text("a\r\nb\nc"), "a\rb\rc", "line ends become Enter");
        assert_eq!(
            paste_text("x\u{1b}[201~\u{3}y"),
            "x[201~y",
            "ESC and Ctrl+C"
        );
        assert_eq!(paste_text("del\u{7f} c1\u{9b}"), "del c1", "DEL and C1");
    }

    #[test]
    fn only_ctrl_shift_chords_and_ctrl_tab_go_to_the_app() {
        let chord = |keys| is_app_chord(&parse(keys));

        assert!(chord("ctrl-shift-c"), "copy");
        assert!(chord("ctrl-shift-v"), "paste");
        assert!(chord("ctrl-tab"), "leave");
        assert!(!chord("ctrl-c"), "Ctrl+C is the server's");
        assert!(!chord("ctrl-q"), "so is Ctrl+Q");
        assert!(!chord("tab"), "and Tab");
        assert!(!chord("escape"), "and Escape");
    }
}
