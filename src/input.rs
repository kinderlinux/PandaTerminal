use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

pub fn encode_key(event: &KeyEvent, application_cursor: bool, shift: bool) -> Option<Vec<u8>> {
    let named = match &event.logical_key {
        Key::Named(named) => *named,
        _ => return encode_text(event.text.as_deref()?),
    };
    encode_named_key(named, application_cursor, shift)
}

pub fn encode_named_key(named: NamedKey, application_cursor: bool, shift: bool) -> Option<Vec<u8>> {
    let bytes: &[u8] = match named {
        NamedKey::Space => b" ",
        NamedKey::Enter => b"\r",
        NamedKey::Backspace => b"\x7f",
        NamedKey::Tab if shift => b"\x1b[Z",
        NamedKey::Tab => b"\t",
        NamedKey::Escape => b"\x1b",
        NamedKey::ArrowUp => {
            if application_cursor {
                b"\x1bOA"
            } else {
                b"\x1b[A"
            }
        }
        NamedKey::ArrowDown => {
            if application_cursor {
                b"\x1bOB"
            } else {
                b"\x1b[B"
            }
        }
        NamedKey::ArrowRight => {
            if application_cursor {
                b"\x1bOC"
            } else {
                b"\x1b[C"
            }
        }
        NamedKey::ArrowLeft => {
            if application_cursor {
                b"\x1bOD"
            } else {
                b"\x1b[D"
            }
        }
        NamedKey::Home => b"\x1b[H",
        NamedKey::End => b"\x1b[F",
        NamedKey::Insert => b"\x1b[2~",
        NamedKey::Delete => b"\x1b[3~",
        NamedKey::PageUp => b"\x1b[5~",
        NamedKey::PageDown => b"\x1b[6~",
        NamedKey::F1 => b"\x1bOP",
        NamedKey::F2 => b"\x1bOQ",
        NamedKey::F3 => b"\x1bOR",
        NamedKey::F4 => b"\x1bOS",
        NamedKey::F5 => b"\x1b[15~",
        NamedKey::F6 => b"\x1b[17~",
        NamedKey::F7 => b"\x1b[18~",
        NamedKey::F8 => b"\x1b[19~",
        NamedKey::F9 => b"\x1b[20~",
        NamedKey::F10 => b"\x1b[21~",
        NamedKey::F11 => return None,
        NamedKey::F12 => b"\x1b[24~",
        _ => return None,
    };
    Some(bytes.to_vec())
}

pub fn encode_text(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() {
        return None;
    }
    Some(text.as_bytes().to_owned())
}

pub fn control_character(key: &Key) -> Option<u8> {
    if matches!(key, Key::Named(NamedKey::Space)) {
        return Some(0);
    }
    let Key::Character(text) = key else {
        return None;
    };
    let ch = text.chars().next()?.to_ascii_uppercase();
    if ch.is_ascii_uppercase() {
        Some(ch as u8 - b'A' + 1)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_space_enter_backspace_and_tabs() {
        assert_eq!(
            encode_named_key(NamedKey::Space, false, false),
            Some(b" ".to_vec())
        );
        assert_eq!(
            encode_named_key(NamedKey::Enter, false, false),
            Some(b"\r".to_vec())
        );
        assert_eq!(
            encode_named_key(NamedKey::Backspace, false, false),
            Some(b"\x7f".to_vec())
        );
        assert_eq!(
            encode_named_key(NamedKey::Tab, false, false),
            Some(b"\t".to_vec())
        );
        assert_eq!(
            encode_named_key(NamedKey::Tab, false, true),
            Some(b"\x1b[Z".to_vec())
        );
    }

    #[test]
    fn encodes_direction_keys_for_both_cursor_modes() {
        assert_eq!(
            encode_named_key(NamedKey::ArrowUp, false, false),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            encode_named_key(NamedKey::ArrowDown, false, false),
            Some(b"\x1b[B".to_vec())
        );
        assert_eq!(
            encode_named_key(NamedKey::ArrowRight, false, false),
            Some(b"\x1b[C".to_vec())
        );
        assert_eq!(
            encode_named_key(NamedKey::ArrowLeft, false, false),
            Some(b"\x1b[D".to_vec())
        );
        assert_eq!(
            encode_named_key(NamedKey::ArrowUp, true, false),
            Some(b"\x1bOA".to_vec())
        );
    }

    #[test]
    fn encodes_ctrl_c_and_ctrl_space() {
        assert_eq!(control_character(&Key::Character("c".into())), Some(0x03));
        assert_eq!(control_character(&Key::Named(NamedKey::Space)), Some(0x00));
    }

    #[test]
    fn forwards_turkish_text_as_utf8() {
        let text = "çğıİöşü";
        assert_eq!(encode_text(text), Some(text.as_bytes().to_vec()));
    }
}
