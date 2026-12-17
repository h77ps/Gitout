//! What a terminal sends to the shell for a key press.
//!
//! Printable characters arrive as text and are sent as UTF-8; this covers keys with no text:
//! arrows, editing keys, function keys, and letters with Ctrl or Alt held.

use egui::{Key, Modifiers};

/// The xterm modifier parameter: 1 + Shift + 2·Alt + 4·Ctrl (only used when one is held).
fn modifier_param(m: Modifiers) -> u8 {
    1 + m.shift as u8 + 2 * m.alt as u8 + 4 * m.ctrl as u8
}

/// `ESC [ 1 ; m X` with modifiers, else `ESC [ X` (or `ESC O X` in application cursor mode).
fn cursor_key(letter: char, m: Modifiers, app_cursor: bool) -> Vec<u8> {
    let p = modifier_param(m);
    if p > 1 {
        format!("\x1b[1;{p}{letter}").into_bytes()
    } else if app_cursor {
        format!("\x1bO{letter}").into_bytes()
    } else {
        format!("\x1b[{letter}").into_bytes()
    }
}

/// `ESC [ n ~`, with `;m` for modifiers.
fn tilde_key(n: u8, m: Modifiers) -> Vec<u8> {
    let p = modifier_param(m);
    if p > 1 { format!("\x1b[{n};{p}~").into_bytes() } else { format!("\x1b[{n}~").into_bytes() }
}

/// F1–F4 are `ESC O P..S` (`ESC [ 1 ; m P..S` with modifiers).
fn ss3_key(letter: char, m: Modifiers) -> Vec<u8> {
    let p = modifier_param(m);
    if p > 1 { format!("\x1b[1;{p}{letter}").into_bytes() } else { format!("\x1bO{letter}").into_bytes() }
}

/// The bytes for `key` with modifiers `m`, or `None` when the key sends nothing itself (a plain
/// letter, which comes as text). `app_cursor` is the terminal's application cursor mode.
pub fn key_bytes(key: Key, m: Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    let esc_if_alt = |bytes: &[u8]| -> Vec<u8> {
        let mut v = if m.alt { vec![0x1b] } else { vec![] };
        v.extend_from_slice(bytes);
        v
    };
    let bytes = match key {
        Key::ArrowUp => cursor_key('A', m, app_cursor),
        Key::ArrowDown => cursor_key('B', m, app_cursor),
        Key::ArrowRight => cursor_key('C', m, app_cursor),
        Key::ArrowLeft => cursor_key('D', m, app_cursor),
        Key::Home => cursor_key('H', m, app_cursor),
        Key::End => cursor_key('F', m, app_cursor),
        Key::Insert => tilde_key(2, m),
        Key::Delete => tilde_key(3, m),
        Key::PageUp => tilde_key(5, m),
        Key::PageDown => tilde_key(6, m),
        Key::F1 => ss3_key('P', m),
        Key::F2 => ss3_key('Q', m),
        Key::F3 => ss3_key('R', m),
        Key::F4 => ss3_key('S', m),
        Key::F5 => tilde_key(15, m),
        Key::F6 => tilde_key(17, m),
        Key::F7 => tilde_key(18, m),
        Key::F8 => tilde_key(19, m),
        Key::F9 => tilde_key(20, m),
        Key::F10 => tilde_key(21, m),
        Key::F11 => tilde_key(23, m),
        Key::F12 => tilde_key(24, m),
        Key::Enter => esc_if_alt(b"\r"),
        Key::Tab if m.shift => b"\x1b[Z".to_vec(),
        Key::Tab => esc_if_alt(b"\t"),
        Key::Backspace if m.ctrl => esc_if_alt(&[0x08]),
        Key::Backspace => esc_if_alt(&[0x7f]),
        Key::Escape => vec![0x1b],
        Key::Space if m.ctrl => esc_if_alt(&[0]),
        _ => {
            let symbol = key.symbol_or_name();
            let mut chars = symbol.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else { return None };
            if m.ctrl {
                let byte = match c.to_ascii_uppercase() {
                    c @ 'A'..='Z' => c as u8 - b'A' + 1,
                    '[' => 0x1b,
                    '\\' => 0x1c,
                    ']' => 0x1d,
                    '^' | '6' => 0x1e,
                    '_' | '-' | '/' => 0x1f,
                    '@' | '2' => 0,
                    _ => return None,
                };
                esc_if_alt(&[byte])
            } else if m.alt && !cfg!(target_os = "macos") {
                // Alt+letter is ESC then the letter (on macOS Option types characters instead)
                let c = if m.shift { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() };
                let mut v = vec![0x1b];
                v.extend(c.to_string().bytes());
                v
            } else {
                return None;
            }
        }
    };
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers::NONE;

    fn k(key: Key, m: Modifiers, app: bool) -> Vec<u8> {
        key_bytes(key, m, app).unwrap_or_default()
    }

    #[test]
    fn cursor_keys_follow_the_cursor_mode_and_modifiers() {
        assert_eq!(k(Key::ArrowUp, NONE, false), b"\x1b[A");
        assert_eq!(k(Key::ArrowUp, NONE, true), b"\x1bOA");
        assert_eq!(k(Key::ArrowLeft, Modifiers::CTRL, false), b"\x1b[1;5D");
        assert_eq!(k(Key::ArrowRight, Modifiers::SHIFT, true), b"\x1b[1;2C");
        assert_eq!(k(Key::Home, NONE, false), b"\x1b[H");
        assert_eq!(k(Key::End, NONE, true), b"\x1bOF");
    }

    #[test]
    fn editing_and_function_keys() {
        assert_eq!(k(Key::Enter, NONE, false), b"\r");
        assert_eq!(k(Key::Backspace, NONE, false), [0x7f]);
        assert_eq!(k(Key::Tab, NONE, false), b"\t");
        assert_eq!(k(Key::Tab, Modifiers::SHIFT, false), b"\x1b[Z");
        assert_eq!(k(Key::Escape, NONE, false), [0x1b]);
        assert_eq!(k(Key::Delete, NONE, false), b"\x1b[3~");
        assert_eq!(k(Key::PageDown, NONE, false), b"\x1b[6~");
        assert_eq!(k(Key::F1, NONE, false), b"\x1bOP");
        assert_eq!(k(Key::F5, NONE, false), b"\x1b[15~");
        assert_eq!(k(Key::F12, Modifiers::SHIFT, false), b"\x1b[24;2~");
    }

    #[test]
    fn ctrl_and_alt_letters() {
        assert_eq!(k(Key::C, Modifiers::CTRL, false), [3]);
        assert_eq!(k(Key::R, Modifiers::CTRL, false), [0x12]);
        assert_eq!(k(Key::OpenBracket, Modifiers::CTRL, false), [0x1b]);
        assert_eq!(k(Key::Space, Modifiers::CTRL, false), [0]);
        if !cfg!(target_os = "macos") {
            assert_eq!(k(Key::B, Modifiers::ALT, false), b"\x1bb");
            assert_eq!(k(Key::Enter, Modifiers::ALT, false), b"\x1b\r");
        }
        // plain letters come as text
        assert_eq!(key_bytes(Key::A, NONE, false), None);
        assert_eq!(key_bytes(Key::A, Modifiers::SHIFT, false), None);
    }
}
