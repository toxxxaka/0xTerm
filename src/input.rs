use alacritty_terminal::term::TermMode;
use egui::{Key, Modifiers};

/// Action produced by a keyboard event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KeyAction {
    None,
    Bytes(Vec<u8>),
    Scroll(i32),
    FontZoom(i32),
    FontReset,
}

/// Convert an egui key event to bytes understood by a terminal.
pub fn key_action(key: Key, modifiers: Modifiers, mode: TermMode) -> KeyAction {
    if modifiers.ctrl && modifiers.alt {
        return KeyAction::None;
    }
    if modifiers.ctrl && modifiers.shift {
        return match key {
            Key::Equals | Key::Plus => KeyAction::FontZoom(1),
            Key::Minus => KeyAction::FontZoom(-1),
            _ => KeyAction::None,
        };
    }

    if modifiers.ctrl && !modifiers.shift && key == Key::Num0 {
        return KeyAction::FontReset;
    }

    if modifiers.ctrl {
        if let Some(byte) = control_byte(key) {
            return KeyAction::Bytes(vec![byte]);
        }
    }

    match key {
        Key::Enter => KeyAction::Bytes(vec![b'\r']),
        Key::Backspace => {
            let mut bytes = Vec::new();
            if modifiers.alt {
                bytes.push(0x1b);
            }
            bytes.push(0x7f);
            KeyAction::Bytes(bytes)
        }
        Key::Tab if modifiers.shift => KeyAction::Bytes(b"\x1b[Z".to_vec()),
        Key::Tab => KeyAction::Bytes(vec![b'\t']),
        Key::Escape => KeyAction::Bytes(vec![0x1b]),
        Key::Insert => KeyAction::Bytes(b"\x1b[2~".to_vec()),
        Key::Delete => KeyAction::Bytes(b"\x1b[3~".to_vec()),
        Key::Home => cursor_key(b'H', modifiers, mode),
        Key::End => cursor_key(b'F', modifiers, mode),
        Key::PageUp if modifiers.shift => KeyAction::Scroll(5),
        Key::PageDown if modifiers.shift => KeyAction::Scroll(-5),
        Key::PageUp => KeyAction::Bytes(b"\x1b[5~".to_vec()),
        Key::PageDown => KeyAction::Bytes(b"\x1b[6~".to_vec()),
        Key::ArrowUp => cursor_key(b'A', modifiers, mode),
        Key::ArrowDown => cursor_key(b'B', modifiers, mode),
        Key::ArrowRight => cursor_key(b'C', modifiers, mode),
        Key::ArrowLeft => cursor_key(b'D', modifiers, mode),
        Key::F1 => function_key(1, modifiers),
        Key::F2 => function_key(2, modifiers),
        Key::F3 => function_key(3, modifiers),
        Key::F4 => function_key(4, modifiers),
        Key::F5 => tilde_function_key(15, modifiers),
        Key::F6 => tilde_function_key(17, modifiers),
        Key::F7 => tilde_function_key(18, modifiers),
        Key::F8 => tilde_function_key(19, modifiers),
        Key::F9 => tilde_function_key(20, modifiers),
        Key::F10 => tilde_function_key(21, modifiers),
        Key::F11 => tilde_function_key(23, modifiers),
        Key::F12 => tilde_function_key(24, modifiers),
        _ => KeyAction::None,
    }
}

/// Convert printable text input to PTY bytes.
pub fn text_payload(text: &str) -> Vec<u8> {
    text.chars()
        .filter(|character| !character.is_control())
        .collect::<String>()
        .into_bytes()
}

pub fn clean_paste(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|c| matches!(c, '\n' | '\t') || !c.is_control())
        .collect()
}

pub fn paste_payload(text: &str, bracketed: bool) -> Vec<u8> {
    let text = clean_paste(text);
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.replace('\n', "\r").into_bytes()
    }
}

fn control_byte(key: Key) -> Option<u8> {
    let byte = match key {
        Key::A => 0x01,
        Key::B => 0x02,
        Key::C => 0x03,
        Key::D => 0x04,
        Key::E => 0x05,
        Key::F => 0x06,
        Key::G => 0x07,
        Key::H => 0x08,
        Key::I => 0x09,
        Key::J => 0x0a,
        Key::K => 0x0b,
        Key::L => 0x0c,
        Key::M => 0x0d,
        Key::N => 0x0e,
        Key::O => 0x0f,
        Key::P => 0x10,
        Key::Q => 0x11,
        Key::R => 0x12,
        Key::S => 0x13,
        Key::T => 0x14,
        Key::U => 0x15,
        Key::V => 0x16,
        Key::W => 0x17,
        Key::X => 0x18,
        Key::Y => 0x19,
        Key::Z => 0x1a,
        Key::OpenBracket => 0x1b,
        Key::Backslash => 0x1c,
        Key::CloseBracket => 0x1d,
        Key::Space => 0x00,
        Key::Minus => 0x1f,
        _ => return None,
    };

    Some(byte)
}

fn cursor_key(letter: u8, modifiers: Modifiers, mode: TermMode) -> KeyAction {
    if modifiers.alt || modifiers.ctrl || modifiers.shift {
        return KeyAction::Bytes(
            format!("\x1b[1;{}{}", modifier_code(modifiers), letter as char).into_bytes(),
        );
    }

    if mode.contains(TermMode::APP_CURSOR) {
        KeyAction::Bytes(vec![0x1b, b'O', letter])
    } else {
        KeyAction::Bytes(vec![0x1b, b'[', letter])
    }
}

fn function_key(number: u8, modifiers: Modifiers) -> KeyAction {
    let letter = match number {
        1 => b'P',
        2 => b'Q',
        3 => b'R',
        _ => b'S',
    };

    if modifiers.alt || modifiers.ctrl || modifiers.shift {
        KeyAction::Bytes(
            format!("\x1b[1;{}{}", modifier_code(modifiers), letter as char).into_bytes(),
        )
    } else {
        KeyAction::Bytes(vec![0x1b, b'O', letter])
    }
}

fn tilde_function_key(number: u8, modifiers: Modifiers) -> KeyAction {
    if modifiers.alt || modifiers.ctrl || modifiers.shift {
        KeyAction::Bytes(format!("\x1b[{};{}~", number, modifier_code(modifiers)).into_bytes())
    } else {
        KeyAction::Bytes(format!("\x1b[{}~", number).into_bytes())
    }
}

fn modifier_code(modifiers: Modifiers) -> u8 {
    1 + u8::from(modifiers.shift) + 2 * u8::from(modifiers.alt) + 4 * u8::from(modifiers.ctrl)
}

#[cfg(test)]
mod tests {
    use super::{key_action, paste_payload, KeyAction};
    use alacritty_terminal::term::TermMode;
    use egui::{Key, Modifiers};

    #[test]
    fn enter_is_carriage_return() {
        assert_eq!(
            key_action(Key::Enter, Modifiers::NONE, TermMode::default()),
            KeyAction::Bytes(vec![b'\r'])
        );
    }

    #[test]
    fn arrows_respect_application_cursor_mode() {
        assert_eq!(
            key_action(Key::ArrowUp, Modifiers::NONE, TermMode::default()),
            KeyAction::Bytes(b"\x1b[A".to_vec())
        );
        assert_eq!(
            key_action(Key::ArrowUp, Modifiers::NONE, TermMode::APP_CURSOR),
            KeyAction::Bytes(b"\x1bOA".to_vec())
        );
    }

    #[test]
    fn control_keys_produce_control_bytes() {
        assert_eq!(
            key_action(Key::D, Modifiers::CTRL, TermMode::default()),
            KeyAction::Bytes(vec![0x04])
        );
    }

    #[test]
    fn bracketed_paste_is_wrapped() {
        assert_eq!(paste_payload("ok", true), b"\x1b[200~ok\x1b[201~".to_vec());
    }

    #[test]
    fn paste_filters_controls_and_normalizes_newlines() {
        let input = "я\r\nx\x03\x1b[201~\u{9b}\r";
        assert_eq!(paste_payload(input, false), "я\rx[201~\r".as_bytes());
        assert_eq!(
            paste_payload(input, true),
            "\x1b[200~я\nx[201~\n\x1b[201~".as_bytes()
        );
    }

    #[test]
    fn shortcuts_preserve_interrupt_and_navigation() {
        let action = |k, m| key_action(k, m, TermMode::default());
        assert_eq!(action(Key::C, Modifiers::CTRL), KeyAction::Bytes(vec![3]));
        assert_eq!(
            action(Key::C, Modifiers::CTRL | Modifiers::SHIFT),
            KeyAction::None
        );
        assert_eq!(
            action(Key::End, Modifiers::CTRL),
            KeyAction::Bytes(b"\x1b[1;5F".to_vec())
        );
    }
}
