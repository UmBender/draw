//! Pure Android `AKeyEvent` (`AKEYCODE_*`, `AMETA_*`) decoder into
//! [`crate::platform::RawEvent`] (T229, ADR-T229-1).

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
