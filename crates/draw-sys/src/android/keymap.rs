//! Pure Android `AKeyEvent` (`AKEYCODE_*`, `AMETA_*`) decoder into
//! [`crate::platform::RawEvent`] (T229, ADR-T229-1).

use crate::platform::{RawEvent, RawKey, RawMods};

/// Key pressed (`AKEY_EVENT_ACTION_DOWN`).
pub const AKEY_EVENT_ACTION_DOWN: i32 = 0;
/// Key released (`AKEY_EVENT_ACTION_UP`).
pub const AKEY_EVENT_ACTION_UP: i32 = 1;

/// Shift modifier mask (`AMETA_SHIFT_ON`).
pub const AMETA_SHIFT_ON: i32 = 0x01;
/// Alt modifier mask (`AMETA_ALT_ON`).
pub const AMETA_ALT_ON: i32 = 0x02;
/// Left Alt modifier mask (`AMETA_ALT_LEFT_ON`).
pub const AMETA_ALT_LEFT_ON: i32 = 0x10;
/// Right Alt modifier mask (`AMETA_ALT_RIGHT_ON`).
pub const AMETA_ALT_RIGHT_ON: i32 = 0x20;
/// Left Shift modifier mask (`AMETA_SHIFT_LEFT_ON`).
pub const AMETA_SHIFT_LEFT_ON: i32 = 0x40;
/// Right Shift modifier mask (`AMETA_SHIFT_RIGHT_ON`).
pub const AMETA_SHIFT_RIGHT_ON: i32 = 0x80;
/// Control modifier mask (`AMETA_CTRL_ON`).
pub const AMETA_CTRL_ON: i32 = 0x1000;
/// Left Control modifier mask (`AMETA_CTRL_LEFT_ON`).
pub const AMETA_CTRL_LEFT_ON: i32 = 0x2000;
/// Right Control modifier mask (`AMETA_CTRL_RIGHT_ON`).
pub const AMETA_CTRL_RIGHT_ON: i32 = 0x4000;

/// Digit `0` keycode (`AKEYCODE_0`).
pub const AKEYCODE_0: i32 = 7;
/// Digit `9` keycode (`AKEYCODE_9`).
pub const AKEYCODE_9: i32 = 16;
/// Up arrow (`AKEYCODE_DPAD_UP`).
pub const AKEYCODE_DPAD_UP: i32 = 19;
/// Down arrow (`AKEYCODE_DPAD_DOWN`).
pub const AKEYCODE_DPAD_DOWN: i32 = 20;
/// Left arrow (`AKEYCODE_DPAD_LEFT`).
pub const AKEYCODE_DPAD_LEFT: i32 = 21;
/// Right arrow (`AKEYCODE_DPAD_RIGHT`).
pub const AKEYCODE_DPAD_RIGHT: i32 = 22;
/// Letter `A` keycode (`AKEYCODE_A`).
pub const AKEYCODE_A: i32 = 29;
/// Letter `Z` keycode (`AKEYCODE_Z`).
pub const AKEYCODE_Z: i32 = 54;
/// Comma keycode (`AKEYCODE_COMMA`).
pub const AKEYCODE_COMMA: i32 = 55;
/// Period keycode (`AKEYCODE_PERIOD`).
pub const AKEYCODE_PERIOD: i32 = 56;
/// Left Alt (`AKEYCODE_ALT_LEFT`).
pub const AKEYCODE_ALT_LEFT: i32 = 57;
/// Right Alt (`AKEYCODE_ALT_RIGHT`).
pub const AKEYCODE_ALT_RIGHT: i32 = 58;
/// Left Shift (`AKEYCODE_SHIFT_LEFT`).
pub const AKEYCODE_SHIFT_LEFT: i32 = 59;
/// Right Shift (`AKEYCODE_SHIFT_RIGHT`).
pub const AKEYCODE_SHIFT_RIGHT: i32 = 60;
/// Tab (`AKEYCODE_TAB`).
pub const AKEYCODE_TAB: i32 = 61;
/// Space bar (`AKEYCODE_SPACE`).
pub const AKEYCODE_SPACE: i32 = 62;
/// Enter (`AKEYCODE_ENTER`).
pub const AKEYCODE_ENTER: i32 = 66;
/// Backspace (`AKEYCODE_DEL`).
pub const AKEYCODE_DEL: i32 = 67;
/// Grave accent (`AKEYCODE_GRAVE`).
pub const AKEYCODE_GRAVE: i32 = 68;
/// Minus (`AKEYCODE_MINUS`).
pub const AKEYCODE_MINUS: i32 = 69;
/// Equals (`AKEYCODE_EQUALS`).
pub const AKEYCODE_EQUALS: i32 = 70;
/// Left bracket (`AKEYCODE_LEFT_BRACKET`).
pub const AKEYCODE_LEFT_BRACKET: i32 = 71;
/// Right bracket (`AKEYCODE_RIGHT_BRACKET`).
pub const AKEYCODE_RIGHT_BRACKET: i32 = 72;
/// Backslash (`AKEYCODE_BACKSLASH`).
pub const AKEYCODE_BACKSLASH: i32 = 73;
/// Semicolon (`AKEYCODE_SEMICOLON`).
pub const AKEYCODE_SEMICOLON: i32 = 74;
/// Apostrophe (`AKEYCODE_APOSTROPHE`).
pub const AKEYCODE_APOSTROPHE: i32 = 75;
/// Slash (`AKEYCODE_SLASH`).
pub const AKEYCODE_SLASH: i32 = 76;
/// Escape (`AKEYCODE_ESCAPE`).
pub const AKEYCODE_ESCAPE: i32 = 111;
/// Forward delete (`AKEYCODE_FORWARD_DEL`).
pub const AKEYCODE_FORWARD_DEL: i32 = 112;
/// Left Control (`AKEYCODE_CTRL_LEFT`).
pub const AKEYCODE_CTRL_LEFT: i32 = 113;
/// Right Control (`AKEYCODE_CTRL_RIGHT`).
pub const AKEYCODE_CTRL_RIGHT: i32 = 114;
/// Home (`AKEYCODE_MOVE_HOME`).
pub const AKEYCODE_MOVE_HOME: i32 = 122;
/// End (`AKEYCODE_MOVE_END`).
pub const AKEYCODE_MOVE_END: i32 = 123;
/// Numpad Enter (`AKEYCODE_NUMPAD_ENTER`).
pub const AKEYCODE_NUMPAD_ENTER: i32 = 160;
/// Back key and gesture (`AKEYCODE_BACK`).
pub const AKEYCODE_BACK: i32 = 4;
/// Flag of a key event that must not be acted on (`AKEY_EVENT_FLAG_CANCELED`).
pub const AKEY_EVENT_FLAG_CANCELED: i32 = 0x20;

/// Turns the Back key into requests (T245).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BackKey {
    held: bool,
    requests: u32,
}

impl BackKey {
    /// Takes a key event. True when it is Back, which must not be decoded.
    pub fn apply(&mut self, action: i32, keycode: i32, flags: i32) -> bool {
        if keycode != AKEYCODE_BACK {
            return false;
        }
        match action {
            AKEY_EVENT_ACTION_DOWN => self.held = true,
            AKEY_EVENT_ACTION_UP => {
                if self.held && flags & AKEY_EVENT_FLAG_CANCELED == 0 {
                    self.requests = self.requests.saturating_add(1);
                }
                self.held = false;
            }
            _ => {}
        }
        true
    }

    /// True once for each request, oldest first.
    pub fn take(&mut self) -> bool {
        let Some(left) = self.requests.checked_sub(1) else {
            return false;
        };
        self.requests = left;
        true
    }
}

/// Maps an Android `AKEYCODE_*` value to a [`RawKey`].
#[must_use]
pub fn map_keycode(keycode: i32) -> RawKey {
    match keycode {
        AKEYCODE_A..=AKEYCODE_Z => {
            let offset = u8::try_from(keycode - AKEYCODE_A).unwrap_or(0);
            RawKey::Letter(char::from(b'A' + offset))
        }
        AKEYCODE_0..=AKEYCODE_9 => {
            let digit = u8::try_from(keycode - AKEYCODE_0).unwrap_or(0);
            RawKey::Digit(digit)
        }
        AKEYCODE_ESCAPE => RawKey::Escape,
        AKEYCODE_SPACE => RawKey::Space,
        AKEYCODE_TAB => RawKey::Tab,
        AKEYCODE_DEL => RawKey::Backspace,
        AKEYCODE_FORWARD_DEL => RawKey::Delete,
        AKEYCODE_ENTER | AKEYCODE_NUMPAD_ENTER => RawKey::Enter,
        AKEYCODE_MOVE_HOME => RawKey::Home,
        AKEYCODE_MOVE_END => RawKey::End,
        AKEYCODE_DPAD_LEFT => RawKey::ArrowLeft,
        AKEYCODE_DPAD_RIGHT => RawKey::ArrowRight,
        AKEYCODE_DPAD_UP => RawKey::ArrowUp,
        AKEYCODE_DPAD_DOWN => RawKey::ArrowDown,
        AKEYCODE_LEFT_BRACKET => RawKey::BracketLeft,
        AKEYCODE_RIGHT_BRACKET => RawKey::BracketRight,
        AKEYCODE_SHIFT_LEFT => RawKey::LeftShift,
        AKEYCODE_SHIFT_RIGHT => RawKey::RightShift,
        AKEYCODE_CTRL_LEFT => RawKey::LeftControl,
        AKEYCODE_CTRL_RIGHT => RawKey::RightControl,
        AKEYCODE_ALT_LEFT => RawKey::LeftAlt,
        AKEYCODE_ALT_RIGHT => RawKey::RightAlt,
        other => RawKey::Other(u32::try_from(other).unwrap_or(0)),
    }
}

/// Decodes Android `AMETA_*` flags into [`RawMods`].
#[must_use]
pub fn decode_mods(meta_state: i32) -> RawMods {
    RawMods {
        shift: (meta_state & (AMETA_SHIFT_ON | AMETA_SHIFT_LEFT_ON | AMETA_SHIFT_RIGHT_ON)) != 0,
        ctrl: (meta_state & (AMETA_CTRL_ON | AMETA_CTRL_LEFT_ON | AMETA_CTRL_RIGHT_ON)) != 0,
        alt: (meta_state & (AMETA_ALT_ON | AMETA_ALT_LEFT_ON | AMETA_ALT_RIGHT_ON)) != 0,
    }
}

fn printable_char(keycode: i32, shift: bool) -> Option<char> {
    const SHIFTED_DIGITS: [char; 10] = [')', '!', '@', '#', '$', '%', '^', '&', '*', '('];
    match keycode {
        AKEYCODE_A..=AKEYCODE_Z => {
            let offset = u8::try_from(keycode - AKEYCODE_A).ok()?;
            let base = if shift { b'A' } else { b'a' };
            Some(char::from(base + offset))
        }
        AKEYCODE_0..=AKEYCODE_9 => {
            let offset = usize::try_from(keycode - AKEYCODE_0).ok()?;
            if shift {
                SHIFTED_DIGITS.get(offset).copied()
            } else {
                let digit = u8::try_from(offset).ok()?;
                Some(char::from(b'0' + digit))
            }
        }
        AKEYCODE_SPACE => Some(' '),
        AKEYCODE_COMMA => Some(if shift { '<' } else { ',' }),
        AKEYCODE_PERIOD => Some(if shift { '>' } else { '.' }),
        AKEYCODE_GRAVE => Some(if shift { '~' } else { '`' }),
        AKEYCODE_MINUS => Some(if shift { '_' } else { '-' }),
        AKEYCODE_EQUALS => Some(if shift { '+' } else { '=' }),
        AKEYCODE_LEFT_BRACKET => Some(if shift { '{' } else { '[' }),
        AKEYCODE_RIGHT_BRACKET => Some(if shift { '}' } else { ']' }),
        AKEYCODE_BACKSLASH => Some(if shift { '|' } else { '\\' }),
        AKEYCODE_SEMICOLON => Some(if shift { ':' } else { ';' }),
        AKEYCODE_APOSTROPHE => Some(if shift { '"' } else { '\'' }),
        AKEYCODE_SLASH => Some(if shift { '?' } else { '/' }),
        _ => None,
    }
}

/// Decodes an Android `AKeyEvent` into [`RawEvent::Key`] and (for printable
/// key-down events without Ctrl/Alt) [`RawEvent::Char`].
pub fn decode_key_event(
    action: i32,
    keycode: i32,
    meta_state: i32,
    repeat_count: i32,
    out: &mut Vec<RawEvent>,
) {
    // Back is a request to the app (`BackKey`), from any source.
    if keycode == AKEYCODE_BACK {
        return;
    }
    let down = match action {
        AKEY_EVENT_ACTION_DOWN => true,
        AKEY_EVENT_ACTION_UP => false,
        _ => return,
    };
    let key = map_keycode(keycode);
    let mods = decode_mods(meta_state);
    let repeat = down && repeat_count > 0;
    out.push(RawEvent::Key {
        key,
        mods,
        down,
        repeat,
    });
    if down
        && !mods.ctrl
        && !mods.alt
        && let Some(ch) = printable_char(keycode, mods.shift)
    {
        out.push(RawEvent::Char { ch, mods, repeat });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{RawEvent, RawKey, RawMods};

    #[test]
    fn keymap_letters_digits_and_editing_keys_map_to_raw_keys() {
        // Arrange / Act / Assert
        assert_eq!(map_keycode(AKEYCODE_A), RawKey::Letter('A'));
        assert_eq!(map_keycode(AKEYCODE_Z), RawKey::Letter('Z'));
        assert_eq!(map_keycode(AKEYCODE_0), RawKey::Digit(0));
        assert_eq!(map_keycode(AKEYCODE_9), RawKey::Digit(9));
        assert_eq!(map_keycode(AKEYCODE_ESCAPE), RawKey::Escape);
        assert_eq!(map_keycode(AKEYCODE_SPACE), RawKey::Space);
        assert_eq!(map_keycode(AKEYCODE_TAB), RawKey::Tab);
        assert_eq!(map_keycode(AKEYCODE_DEL), RawKey::Backspace);
        assert_eq!(map_keycode(AKEYCODE_FORWARD_DEL), RawKey::Delete);
        assert_eq!(map_keycode(AKEYCODE_ENTER), RawKey::Enter);
        assert_eq!(map_keycode(AKEYCODE_NUMPAD_ENTER), RawKey::Enter);
        assert_eq!(map_keycode(AKEYCODE_MOVE_HOME), RawKey::Home);
        assert_eq!(map_keycode(AKEYCODE_MOVE_END), RawKey::End);
        assert_eq!(map_keycode(AKEYCODE_DPAD_LEFT), RawKey::ArrowLeft);
        assert_eq!(map_keycode(AKEYCODE_DPAD_RIGHT), RawKey::ArrowRight);
        assert_eq!(map_keycode(AKEYCODE_DPAD_UP), RawKey::ArrowUp);
        assert_eq!(map_keycode(AKEYCODE_DPAD_DOWN), RawKey::ArrowDown);
        assert_eq!(map_keycode(AKEYCODE_LEFT_BRACKET), RawKey::BracketLeft);
        assert_eq!(map_keycode(AKEYCODE_RIGHT_BRACKET), RawKey::BracketRight);
        assert_eq!(map_keycode(AKEYCODE_SHIFT_LEFT), RawKey::LeftShift);
        assert_eq!(map_keycode(AKEYCODE_SHIFT_RIGHT), RawKey::RightShift);
        assert_eq!(map_keycode(AKEYCODE_CTRL_LEFT), RawKey::LeftControl);
        assert_eq!(map_keycode(AKEYCODE_CTRL_RIGHT), RawKey::RightControl);
        assert_eq!(map_keycode(AKEYCODE_ALT_LEFT), RawKey::LeftAlt);
        assert_eq!(map_keycode(AKEYCODE_ALT_RIGHT), RawKey::RightAlt);
    }

    #[test]
    fn keymap_modifiers_extract_shift_ctrl_alt_bits() {
        // Arrange / Act / Assert
        assert_eq!(decode_mods(0), RawMods::default());
        assert_eq!(
            decode_mods(AMETA_SHIFT_ON),
            RawMods {
                shift: true,
                ctrl: false,
                alt: false,
            }
        );
        assert_eq!(
            decode_mods(AMETA_CTRL_LEFT_ON | AMETA_ALT_RIGHT_ON),
            RawMods {
                shift: false,
                ctrl: true,
                alt: true,
            }
        );
        assert_eq!(
            decode_mods(AMETA_SHIFT_RIGHT_ON | AMETA_CTRL_ON | AMETA_ALT_LEFT_ON),
            RawMods {
                shift: true,
                ctrl: true,
                alt: true,
            }
        );
    }

    #[test]
    fn keymap_key_down_emits_key_and_printable_char_unless_ctrl_or_alt_held() {
        // Arrange
        let mut plain = Vec::new();
        let mut shifted = Vec::new();
        let mut with_ctrl = Vec::new();
        let mut key_up = Vec::new();

        // Act
        decode_key_event(AKEY_EVENT_ACTION_DOWN, AKEYCODE_A, 0, 0, &mut plain);
        decode_key_event(
            AKEY_EVENT_ACTION_DOWN,
            AKEYCODE_A,
            AMETA_SHIFT_ON,
            1,
            &mut shifted,
        );
        decode_key_event(
            AKEY_EVENT_ACTION_DOWN,
            AKEYCODE_Z,
            AMETA_CTRL_ON,
            0,
            &mut with_ctrl,
        );
        decode_key_event(AKEY_EVENT_ACTION_UP, AKEYCODE_A, 0, 0, &mut key_up);

        // Assert
        assert_eq!(
            plain,
            vec![
                RawEvent::Key {
                    key: RawKey::Letter('A'),
                    mods: RawMods::default(),
                    down: true,
                    repeat: false,
                },
                RawEvent::Char {
                    ch: 'a',
                    mods: RawMods::default(),
                    repeat: false,
                },
            ]
        );
        assert_eq!(
            shifted,
            vec![
                RawEvent::Key {
                    key: RawKey::Letter('A'),
                    mods: RawMods {
                        shift: true,
                        ctrl: false,
                        alt: false,
                    },
                    down: true,
                    repeat: true,
                },
                RawEvent::Char {
                    ch: 'A',
                    mods: RawMods {
                        shift: true,
                        ctrl: false,
                        alt: false,
                    },
                    repeat: true,
                },
            ]
        );
        assert_eq!(
            with_ctrl,
            vec![RawEvent::Key {
                key: RawKey::Letter('Z'),
                mods: RawMods {
                    shift: false,
                    ctrl: true,
                    alt: false,
                },
                down: true,
                repeat: false,
            }]
        );
        assert_eq!(
            key_up,
            vec![RawEvent::Key {
                key: RawKey::Letter('A'),
                mods: RawMods::default(),
                down: false,
                repeat: false,
            }]
        );
    }

    /// T245 AC-1: one press of Back is one request and never a key.
    #[test]
    fn back_is_a_request_not_a_key() {
        /// The action and the flags of one key event.
        type Event = (i32, i32);
        /// A name, the events and the requests they make.
        type Case = (&'static str, &'static [Event], u32);

        const DOWN: Event = (AKEY_EVENT_ACTION_DOWN, 0);
        const UP: Event = (AKEY_EVENT_ACTION_UP, 0);
        const CANCELED_UP: Event = (AKEY_EVENT_ACTION_UP, AKEY_EVENT_FLAG_CANCELED);
        // Android sets other flags too, such as FROM_SYSTEM (0x8).
        const SYSTEM_UP: Event = (AKEY_EVENT_ACTION_UP, 0x8);

        let cases: [Case; 8] = [
            ("press", &[DOWN, UP], 1),
            ("press with other flags", &[DOWN, SYSTEM_UP], 1),
            ("two presses", &[DOWN, UP, DOWN, UP], 2),
            ("down alone", &[DOWN], 0),
            ("repeats", &[DOWN, DOWN, DOWN], 0),
            ("held, then released", &[DOWN, DOWN, DOWN, UP], 1),
            ("up without its down", &[UP], 0),
            ("cancelled, then a late up", &[DOWN, CANCELED_UP, UP], 0),
        ];
        for (name, events, expected) in cases {
            // Arrange
            let mut back = BackKey::default();

            // Act
            for &(action, flags) in events {
                assert!(back.apply(action, AKEYCODE_BACK, flags), "{name}");
            }

            // Assert
            for _ in 0..expected {
                assert!(back.take(), "{name}");
            }
            assert!(!back.take(), "{name}");
        }

        // Act, Assert: Back is not decoded, not even from a soft keyboard.
        let mut events = Vec::new();
        for action in [AKEY_EVENT_ACTION_DOWN, AKEY_EVENT_ACTION_UP] {
            decode_key_event(action, AKEYCODE_BACK, 0, 0, &mut events);
        }
        assert_eq!(events, []);

        // Act, Assert: another key is left alone.
        let mut back = BackKey::default();
        for action in [AKEY_EVENT_ACTION_DOWN, AKEY_EVENT_ACTION_UP] {
            assert!(!back.apply(action, AKEYCODE_ESCAPE, 0));
        }
        assert!(!back.take());
    }

    #[test]
    fn keymap_unknown_keycode_maps_to_other_without_panicking() {
        // Arrange
        let mut events = Vec::new();

        // Act
        let negative = map_keycode(-5);
        let high = map_keycode(9999);
        decode_key_event(AKEY_EVENT_ACTION_DOWN, 9999, 0, 0, &mut events);

        // Assert
        assert_eq!(negative, RawKey::Other(0));
        assert_eq!(high, RawKey::Other(9999));
        assert_eq!(
            events,
            vec![RawEvent::Key {
                key: RawKey::Other(9999),
                mods: RawMods::default(),
                down: true,
                repeat: false,
            }]
        );
    }
}
