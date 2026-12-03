//! The pure Win32 message decoders (T188 AC-1 to AC-3). They need no
//! window, so they run on every OS.

use draw_sys::platform::{RawButton, RawEvent, RawKey, RawMods};
use draw_sys::win32::decode::{
    KeyMessage, KeyboardState, PointerState, Utf16Joiner, VK_CONTROL, VK_MENU, VK_SHIFT,
    WHEEL_DELTA, WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_POINTERUPDATE,
    WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP, client_point, is_altgr_ctrl, pointer_buttons, raw_key,
    repeat_from_lparam, wheel,
};
use draw_sys::win32::decode::{
    PEN_PRESSURE_MAX, PenSample, PenState, dibv5_from_rgba, pen_device_name, pen_pressure,
};
use draw_sys::win32::decode::{
    SIZE_MINIMIZED, SIZE_RESTORED, SuggestedRect, WM_CLOSE, WM_DPICHANGED, WM_ENDSESSION,
    WM_QUERYENDSESSION, WM_SIZE, WindowMessage, decode, dpi_from_wparam, logical_to_physical,
    scale_from_dpi, size_from_lparam, suggested_rect, window_metrics,
};

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

/// An `LPARAM` with `low` in its low word and `high` in its high word.
fn lparam(low: u16, high: u16) -> isize {
    ((i32::from(high) << 16) | i32::from(low)) as isize
}

/// A `WPARAM` with `low` in its low word and `high` in its high word.
fn wparam(low: u16, high: u16) -> usize {
    (usize::from(high) << 16) | usize::from(low)
}

#[test]
fn size_from_lparam_reads_the_low_and_high_words() {
    // Arrange
    let packed = lparam(1280, 800);

    // Act
    let size = size_from_lparam(packed);

    // Assert
    assert_eq!(size, (1280, 800));
}

#[test]
fn size_from_lparam_ignores_the_upper_bits() {
    // Arrange: a 64-bit LPARAM with junk above the two words.
    let packed = lparam(640, 480) | !0xFFFF_FFFF;

    // Act
    let size = size_from_lparam(packed);

    // Assert
    assert_eq!(size, (640, 480));
}

#[test]
fn dpi_from_wparam_reads_the_low_word() {
    // Arrange
    let packed = wparam(144, 144);

    // Act
    let dpi = dpi_from_wparam(packed);

    // Assert
    assert_eq!(dpi, 144);
}

#[test]
fn suggested_rect_turns_edges_into_position_and_size() {
    // Arrange: left, top, right, bottom.
    let edges = [-10, 20, 1270, 820];

    // Act
    let rect = suggested_rect(edges);

    // Assert
    assert_eq!(
        rect,
        SuggestedRect {
            x: -10,
            y: 20,
            width: 1280,
            height: 800,
        }
    );
}

#[test]
fn suggested_rect_with_inverted_edges_is_empty() {
    // Arrange
    let edges = [100, 100, 50, 40];

    // Act
    let rect = suggested_rect(edges);

    // Assert
    assert_eq!((rect.width, rect.height), (0, 0));
}

#[test]
fn suggested_rect_with_extreme_edges_does_not_overflow() {
    // Arrange
    let edges = [i32::MIN, i32::MIN, i32::MAX, i32::MAX];

    // Act
    let rect = suggested_rect(edges);

    // Assert
    assert_eq!((rect.width, rect.height), (u32::MAX, u32::MAX));
}

#[test]
fn scale_from_dpi_is_dpi_over_96() {
    // Act / Assert
    assert!(close(scale_from_dpi(96), 1.0));
    assert!(close(scale_from_dpi(120), 1.25));
    assert!(close(scale_from_dpi(144), 1.5));
    assert!(close(scale_from_dpi(192), 2.0));
}

#[test]
fn scale_from_dpi_zero_is_one() {
    // Act
    let scale = scale_from_dpi(0);

    // Assert
    assert!(close(scale, 1.0));
}

#[test]
fn logical_to_physical_scales_by_dpi_and_rounds() {
    // Act / Assert
    assert_eq!(logical_to_physical(1280, 96), 1280);
    assert_eq!(logical_to_physical(1280, 144), 1920);
    assert_eq!(logical_to_physical(800, 120), 1000);
    // 101 × 1.25 = 126.25 rounds down, 102 × 1.25 = 127.5 rounds up.
    assert_eq!(logical_to_physical(101, 120), 126);
    assert_eq!(logical_to_physical(102, 120), 128);
}

#[test]
fn logical_to_physical_with_zero_dpi_keeps_the_size() {
    // Act / Assert
    assert_eq!(logical_to_physical(1280, 0), 1280);
}

#[test]
fn logical_to_physical_saturates() {
    // Act / Assert
    assert_eq!(logical_to_physical(u32::MAX, 960), u32::MAX);
}

#[test]
fn window_metrics_divides_by_the_scale() {
    // Act
    let metrics = window_metrics(1920, 1200, 144);

    // Assert
    assert!(close(metrics.width, 1280.0));
    assert!(close(metrics.height, 800.0));
    assert!(close(metrics.scale, 1.5));
}

#[test]
fn decode_size_restored_is_resize() {
    // Act
    let message = decode(WM_SIZE, SIZE_RESTORED, lparam(800, 600));

    // Assert
    assert_eq!(
        message,
        WindowMessage::Resize {
            width: 800,
            height: 600,
        }
    );
}

#[test]
fn decode_size_minimized_is_minimized() {
    // Act
    let message = decode(WM_SIZE, SIZE_MINIMIZED, 0);

    // Assert
    assert_eq!(message, WindowMessage::Minimized);
}

#[test]
fn decode_dpi_changed_reads_the_dpi() {
    // Act
    let message = decode(WM_DPICHANGED, wparam(192, 192), 0);

    // Assert
    assert_eq!(message, WindowMessage::DpiChanged { dpi: 192 });
}

#[test]
fn decode_close_is_close() {
    // Act
    let message = decode(WM_CLOSE, 0, 0);

    // Assert
    assert_eq!(message, WindowMessage::Close);
}

#[test]
fn decode_query_end_session_is_query() {
    // Act
    let message = decode(WM_QUERYENDSESSION, 0, 0);

    // Assert
    assert_eq!(message, WindowMessage::QueryEndSession);
}

#[test]
fn decode_end_session_reads_whether_it_ends() {
    // Act
    let ending = decode(WM_ENDSESSION, 1, 0);
    let cancelled = decode(WM_ENDSESSION, 0, 0);

    // Assert
    assert_eq!(ending, WindowMessage::EndSession { ending: true });
    assert_eq!(cancelled, WindowMessage::EndSession { ending: false });
}

#[test]
fn decode_other_message_is_other() {
    // Act: WM_PAINT.
    let message = decode(0x000F, 0, 0);

    // Assert
    assert_eq!(message, WindowMessage::Other);
}

// ---- T190: keyboard, text, pointer and wheel -------------------------

/// A key message `LPARAM`: repeat count 1, `scan` in bits 16..24, the
/// extended flag in bit 24 and the previous-state (repeat) flag in bit 30.
fn key_lparam(scan: u8, extended: bool, repeat: bool) -> isize {
    1 | (isize::from(scan) << 16) | (isize::from(extended) << 24) | (isize::from(repeat) << 30)
}

fn key_message(message: u32, vk: u16, lparam: isize, time: u32) -> KeyMessage {
    KeyMessage {
        message,
        wparam: usize::from(vk),
        lparam,
        time,
    }
}

/// The synthetic left Ctrl down of `AltGr` at `time`.
fn altgr_ctrl_down(time: u32) -> KeyMessage {
    key_message(WM_KEYDOWN, VK_CONTROL, key_lparam(0x1D, false, false), time)
}

/// The right Alt down of `AltGr` at `time`.
fn altgr_alt_down(time: u32) -> KeyMessage {
    key_message(WM_KEYDOWN, VK_MENU, key_lparam(0x38, true, false), time)
}

fn mods(shift: bool, ctrl: bool, alt: bool) -> RawMods {
    RawMods { shift, ctrl, alt }
}

/// The expected `KeyboardState::key` result for a key event.
#[allow(clippy::unnecessary_wraps)]
fn key_event(key: RawKey, mods: RawMods, down: bool, repeat: bool) -> Option<RawEvent> {
    Some(RawEvent::Key {
        key,
        mods,
        down,
        repeat,
    })
}

fn wheel_amounts(event: Option<RawEvent>) -> (f32, f32) {
    match event {
        Some(RawEvent::Wheel { dx, dy }) => (dx, dy),
        other => panic!("expected a wheel event, got {other:?}"),
    }
}

#[test]
fn vk_letters_and_digits_map_to_raw_keys() {
    // Arrange
    let plain = key_lparam(0x1E, false, false);

    // Act / Assert
    for (offset, letter) in ('A'..='Z').enumerate() {
        assert_eq!(raw_key(0x41 + offset, plain), RawKey::Letter(letter));
    }
    for digit in 0..=9u8 {
        assert_eq!(
            raw_key(0x30 + usize::from(digit), plain),
            RawKey::Digit(digit)
        );
    }
}

#[test]
fn vk_named_keys_map_to_raw_keys() {
    // Arrange
    let plain = key_lparam(0, false, false);
    let named = [
        (0x1B, RawKey::Escape),
        (0x20, RawKey::Space),
        (0x09, RawKey::Tab),
        (0x08, RawKey::Backspace),
        (0x2E, RawKey::Delete),
        (0x0D, RawKey::Enter),
        (0x24, RawKey::Home),
        (0x23, RawKey::End),
        (0x25, RawKey::ArrowLeft),
        (0x26, RawKey::ArrowUp),
        (0x27, RawKey::ArrowRight),
        (0x28, RawKey::ArrowDown),
        (0xDB, RawKey::BracketLeft),
        (0xDD, RawKey::BracketRight),
    ];

    // Act / Assert
    for (vk, key) in named {
        assert_eq!(raw_key(vk, plain), key, "vk {vk:#04x}");
    }
}

#[test]
fn vk_modifier_sides_map_to_raw_keys() {
    // Arrange
    let shift = usize::from(VK_SHIFT);
    let control = usize::from(VK_CONTROL);
    let menu = usize::from(VK_MENU);

    // Act / Assert: generic codes, side from the scan code or extended bit.
    assert_eq!(
        raw_key(shift, key_lparam(0x2A, false, false)),
        RawKey::LeftShift
    );
    assert_eq!(
        raw_key(shift, key_lparam(0x36, false, false)),
        RawKey::RightShift
    );
    assert_eq!(
        raw_key(control, key_lparam(0x1D, false, false)),
        RawKey::LeftControl
    );
    assert_eq!(
        raw_key(control, key_lparam(0x1D, true, false)),
        RawKey::RightControl
    );
    assert_eq!(
        raw_key(menu, key_lparam(0x38, false, false)),
        RawKey::LeftAlt
    );
    assert_eq!(
        raw_key(menu, key_lparam(0x38, true, false)),
        RawKey::RightAlt
    );

    // Sided codes map directly.
    let plain = key_lparam(0, false, false);
    assert_eq!(raw_key(0xA0, plain), RawKey::LeftShift);
    assert_eq!(raw_key(0xA1, plain), RawKey::RightShift);
    assert_eq!(raw_key(0xA2, plain), RawKey::LeftControl);
    assert_eq!(raw_key(0xA3, plain), RawKey::RightControl);
    assert_eq!(raw_key(0xA4, plain), RawKey::LeftAlt);
    assert_eq!(raw_key(0xA5, plain), RawKey::RightAlt);
}

#[test]
fn vk_unknown_is_other() {
    // Arrange: F1 and VK_OEM_1.
    let plain = key_lparam(0x3B, false, false);

    // Act / Assert
    assert_eq!(raw_key(0x70, plain), RawKey::Other(0x70));
    assert_eq!(raw_key(0xBA, plain), RawKey::Other(0xBA));
}

#[test]
fn repeat_bit_sets_repeat() {
    // Arrange
    let mut state = KeyboardState::default();
    let first = key_message(WM_KEYDOWN, 0x41, key_lparam(0x1E, false, false), 1);
    let again = key_message(WM_KEYDOWN, 0x41, key_lparam(0x1E, false, true), 2);
    // A key up always has bit 30 set: it is never a repeat.
    let up = key_message(WM_KEYUP, 0x41, key_lparam(0x1E, false, true), 3);

    // Act / Assert
    assert!(!repeat_from_lparam(first.lparam));
    assert!(repeat_from_lparam(again.lparam));
    let none = RawMods::default();
    assert_eq!(
        state.key(&first, None),
        key_event(RawKey::Letter('A'), none, true, false)
    );
    assert_eq!(
        state.key(&again, None),
        key_event(RawKey::Letter('A'), none, true, true)
    );
    assert_eq!(
        state.key(&up, None),
        key_event(RawKey::Letter('A'), none, false, false)
    );
}

#[test]
fn key_events_carry_mods_and_down() {
    // Arrange
    let mut state = KeyboardState::default();
    let shift_down = key_message(WM_KEYDOWN, VK_SHIFT, key_lparam(0x2A, false, false), 1);
    let a_down = key_message(WM_KEYDOWN, 0x41, key_lparam(0x1E, false, false), 2);
    let shift_up = key_message(WM_KEYUP, VK_SHIFT, key_lparam(0x2A, false, true), 3);
    let a_up = key_message(WM_KEYUP, 0x41, key_lparam(0x1E, false, true), 4);
    let alt_down = key_message(WM_SYSKEYDOWN, VK_MENU, key_lparam(0x38, false, false), 5);
    let alt_up = key_message(WM_SYSKEYUP, VK_MENU, key_lparam(0x38, false, true), 6);
    let not_a_key = key_message(WM_CHAR, 0x61, key_lparam(0x1E, false, false), 7);

    // Act / Assert: mods are the state after the key.
    let shift = mods(true, false, false);
    let none = RawMods::default();
    assert_eq!(
        state.key(&shift_down, None),
        key_event(RawKey::LeftShift, shift, true, false)
    );
    assert_eq!(
        state.key(&a_down, None),
        key_event(RawKey::Letter('A'), shift, true, false)
    );
    assert_eq!(
        state.key(&shift_up, None),
        key_event(RawKey::LeftShift, none, false, false)
    );
    assert_eq!(
        state.key(&a_up, None),
        key_event(RawKey::Letter('A'), none, false, false)
    );
    let alt = mods(false, false, true);
    assert_eq!(
        state.key(&alt_down, None),
        key_event(RawKey::LeftAlt, alt, true, false)
    );
    assert_eq!(
        state.key(&alt_up, None),
        key_event(RawKey::LeftAlt, none, false, false)
    );
    assert_eq!(state.key(&not_a_key, None), None);
}

#[test]
fn utf16_surrogate_pairs_join() {
    // Arrange: U+1F600 is D83D DE00.
    let mut joiner = Utf16Joiner::default();

    // Act / Assert
    assert_eq!(joiner.push(0x0041), Some('A'));
    assert_eq!(joiner.push(0xD83D), None);
    assert_eq!(joiner.push(0xDE00), Some('\u{1F600}'));
    assert_eq!(joiner.push(0x00E9), Some('é'));
}

#[test]
fn lone_surrogate_is_dropped() {
    // Arrange
    let mut joiner = Utf16Joiner::default();
    let mut state = KeyboardState::default();

    // Act / Assert: a low surrogate with no high one before it.
    assert_eq!(joiner.push(0xDE00), None);
    assert_eq!(joiner.push(0x0042), Some('B'));
    assert_eq!(state.text(0xDE00, key_lparam(0, false, false)), None);
}

#[test]
fn high_surrogate_then_bmp_keeps_the_bmp_char() {
    // Arrange
    let mut joiner = Utf16Joiner::default();

    // Act / Assert: the high one is dropped, the new unit decodes alone.
    assert_eq!(joiner.push(0xD83D), None);
    assert_eq!(joiner.push(0x0042), Some('B'));
    assert_eq!(joiner.push(0xDE00), None);

    // A second high one replaces the first and still joins.
    assert_eq!(joiner.push(0xD83D), None);
    assert_eq!(joiner.push(0xD83D), None);
    assert_eq!(joiner.push(0xDE00), Some('\u{1F600}'));
}

#[test]
fn control_characters_are_not_text() {
    // Arrange: Backspace, Tab, Enter, Escape, Ctrl+A, Delete.
    let mut state = KeyboardState::default();
    let plain = key_lparam(0, false, false);

    // Act / Assert
    for unit in [0x08, 0x09, 0x0D, 0x1B, 0x01, 0x7F] {
        assert_eq!(state.text(unit, plain), None, "unit {unit:#04x}");
    }
    assert!(matches!(
        state.text(0x20, plain),
        Some(RawEvent::Char { ch: ' ', .. })
    ));
}

#[test]
fn char_events_carry_repeat_and_mods() {
    // Arrange
    let mut state = KeyboardState::default();
    let shift_down = key_message(WM_KEYDOWN, VK_SHIFT, key_lparam(0x2A, false, false), 1);
    state.key(&shift_down, None);

    // Act
    let first = state.text(usize::from(b'A'), key_lparam(0x1E, false, false));
    let again = state.text(usize::from(b'A'), key_lparam(0x1E, false, true));

    // Assert
    let shift = mods(true, false, false);
    assert_eq!(
        first,
        Some(RawEvent::Char {
            ch: 'A',
            mods: shift,
            repeat: false
        })
    );
    assert_eq!(
        again,
        Some(RawEvent::Char {
            ch: 'A',
            mods: shift,
            repeat: true
        })
    );
    assert_eq!((WM_CHAR, WM_SYSCHAR), (0x0102, 0x0106));
}

#[test]
fn altgr_pair_is_not_ctrl() {
    // Arrange
    let mut state = KeyboardState::default();
    let ctrl = altgr_ctrl_down(100);
    let alt = altgr_alt_down(100);

    // Act
    let ctrl_event = state.key(&ctrl, Some(&alt));
    let alt_event = state.key(&alt, None);

    // Assert
    assert!(is_altgr_ctrl(&ctrl, Some(&alt)));
    assert_eq!(ctrl_event, None);
    assert_eq!(
        alt_event,
        key_event(RawKey::RightAlt, RawMods::default(), true, false)
    );
}

#[test]
fn altgr_detection_needs_the_same_time_and_sides() {
    // Arrange
    let ctrl = altgr_ctrl_down(100);
    let sys_ctrl = KeyMessage {
        message: WM_SYSKEYDOWN,
        ..ctrl
    };
    let later_alt = altgr_alt_down(101);
    let left_alt = key_message(WM_KEYDOWN, VK_MENU, key_lparam(0x38, false, false), 100);
    let right_ctrl = key_message(WM_KEYDOWN, VK_CONTROL, key_lparam(0x1D, true, false), 100);
    let alt_up = key_message(WM_KEYUP, VK_MENU, key_lparam(0x38, true, true), 100);

    // Act / Assert
    assert!(is_altgr_ctrl(&sys_ctrl, Some(&altgr_alt_down(100))));
    assert!(!is_altgr_ctrl(&ctrl, None));
    assert!(!is_altgr_ctrl(&ctrl, Some(&later_alt)));
    assert!(!is_altgr_ctrl(&ctrl, Some(&left_alt)));
    assert!(!is_altgr_ctrl(&right_ctrl, Some(&altgr_alt_down(100))));
    assert!(!is_altgr_ctrl(&ctrl, Some(&alt_up)));
}

#[test]
fn altgr_release_is_not_ctrl() {
    // Arrange
    let mut state = KeyboardState::default();
    let ctrl = altgr_ctrl_down(100);
    let alt = altgr_alt_down(100);
    state.key(&ctrl, Some(&alt));
    state.key(&alt, None);
    let ctrl_up = key_message(WM_KEYUP, VK_CONTROL, key_lparam(0x1D, false, true), 200);
    let alt_up = key_message(WM_KEYUP, VK_MENU, key_lparam(0x38, true, true), 200);
    let c_down = key_message(WM_KEYDOWN, 0x43, key_lparam(0x2E, false, false), 300);

    // Act
    let ctrl_event = state.key(&ctrl_up, None);
    let alt_event = state.key(&alt_up, None);
    let after = state.key(&c_down, None);

    // Assert: AltGr ended, nothing left held.
    let none = RawMods::default();
    assert_eq!(ctrl_event, None);
    assert_eq!(alt_event, key_event(RawKey::RightAlt, none, false, false));
    assert_eq!(after, key_event(RawKey::Letter('C'), none, true, false));
}

#[test]
fn altgr_char_has_no_ctrl() {
    // Arrange: AltGr+Q is '/' on Brazilian ABNT2.
    let mut state = KeyboardState::default();
    let ctrl = altgr_ctrl_down(100);
    let alt = altgr_alt_down(100);
    state.key(&ctrl, Some(&alt));
    state.key(&alt, None);
    let q_down = key_message(WM_KEYDOWN, 0x51, key_lparam(0x10, false, false), 110);

    // Act
    let key = state.key(&q_down, None);
    let text = state.text(usize::from(b'/'), key_lparam(0x10, false, false));

    // Assert
    let none = RawMods::default();
    assert_eq!(key, key_event(RawKey::Letter('Q'), none, true, false));
    assert_eq!(
        text,
        Some(RawEvent::Char {
            ch: '/',
            mods: none,
            repeat: false
        })
    );
}

#[test]
fn real_ctrl_alt_is_ctrl_and_alt() {
    // Arrange: left Ctrl, then left Alt pressed later.
    let mut state = KeyboardState::default();
    let ctrl = altgr_ctrl_down(100);
    let alt = key_message(WM_KEYDOWN, VK_MENU, key_lparam(0x38, false, false), 150);

    // Act
    let ctrl_event = state.key(&ctrl, Some(&alt));
    let alt_event = state.key(&alt, None);

    // Assert
    assert_eq!(
        ctrl_event,
        key_event(RawKey::LeftControl, mods(false, true, false), true, false)
    );
    assert_eq!(
        alt_event,
        key_event(RawKey::LeftAlt, mods(false, true, true), true, false)
    );
}

#[test]
fn ctrl_alone_waiting_for_no_next_is_ctrl() {
    // Arrange
    let mut state = KeyboardState::default();
    let ctrl = altgr_ctrl_down(100);
    let z_down = key_message(WM_KEYDOWN, 0x5A, key_lparam(0x2C, false, false), 120);

    // Act
    let ctrl_event = state.key(&ctrl, None);
    let z_event = state.key(&z_down, None);

    // Assert
    let ctrl_mods = mods(false, true, false);
    assert_eq!(
        ctrl_event,
        key_event(RawKey::LeftControl, ctrl_mods, true, false)
    );
    assert_eq!(
        z_event,
        key_event(RawKey::Letter('Z'), ctrl_mods, true, false)
    );
}

#[test]
fn reset_clears_held_mods() {
    // Arrange: Shift and Ctrl held, half a surrogate pair typed.
    let mut state = KeyboardState::default();
    let shift_down = key_message(WM_KEYDOWN, VK_SHIFT, key_lparam(0x2A, false, false), 1);
    let ctrl_down = altgr_ctrl_down(2);
    state.key(&shift_down, None);
    state.key(&ctrl_down, None);
    let plain = key_lparam(0, false, false);
    assert_eq!(state.text(0xD83D, plain), None);
    let a_down = key_message(WM_KEYDOWN, 0x41, key_lparam(0x1E, false, false), 3);

    // Act
    state.reset();

    // Assert
    let none = RawMods::default();
    assert_eq!(
        state.key(&a_down, None),
        key_event(RawKey::Letter('A'), none, true, false)
    );
    assert_eq!(state.text(0xDE00, plain), None);
}

#[test]
fn reset_ends_altgr() {
    // Arrange
    let mut state = KeyboardState::default();
    let ctrl = altgr_ctrl_down(100);
    let alt = altgr_alt_down(100);
    state.key(&ctrl, Some(&alt));
    state.key(&alt, None);
    let real_ctrl = altgr_ctrl_down(500);

    // Act
    state.reset();
    let event = state.key(&real_ctrl, None);

    // Assert: a later Ctrl is a real Ctrl again.
    assert_eq!(
        event,
        key_event(RawKey::LeftControl, mods(false, true, false), true, false)
    );
}

#[test]
fn pointer_coordinates_are_physical() {
    // Arrange: screen point (1100, 650), client origin (1000, 600).
    let packed = lparam(1100, 650);

    // Act
    let (x, y) = client_point(packed, (1000, 600));

    // Assert
    assert!(close(x, 100.0) && close(y, 50.0), "({x}, {y})");
}

#[test]
fn pointer_negative_screen_coordinates_decode() {
    // Arrange: a monitor left of and above the primary one.
    let x_word = (-1800i16).cast_unsigned();
    let y_word = (-40i16).cast_unsigned();
    let packed = lparam(x_word, y_word);

    // Act
    let (x, y) = client_point(packed, (-1920, -100));
    let wide = client_point(packed | !0xFFFF_FFFF, (-1920, -100));

    // Assert
    assert!(close(x, 120.0) && close(y, 60.0), "({x}, {y})");
    assert_eq!(wide, (x, y));
}

#[test]
fn pointer_button_flags_map_to_buttons() {
    // Arrange / Act / Assert: the low word (the pointer id) and the other
    // flags (INRANGE 0x2, INCONTACT 0x4) are ignored.
    assert_eq!(pointer_buttons(wparam(1, 0x0000)), 0);
    assert_eq!(pointer_buttons(wparam(1, 0x0010)), 0b0_0001);
    assert_eq!(pointer_buttons(wparam(1, 0x0020)), 0b0_0010);
    assert_eq!(pointer_buttons(wparam(1, 0x0040)), 0b0_0100);
    assert_eq!(pointer_buttons(wparam(1, 0x0080)), 0b0_1000);
    assert_eq!(pointer_buttons(wparam(1, 0x0100)), 0b1_0000);
    assert_eq!(pointer_buttons(wparam(0xFFFF, 0x0016)), 0b0_0001);
    assert_eq!(pointer_buttons(wparam(1, 0x01F6)), 0b1_1111);
}

#[test]
fn pointer_state_emits_move_then_button_changes() {
    // Arrange
    let mut state = PointerState::default();
    let mut first = Vec::new();
    let mut press = Vec::new();
    let mut swap = Vec::new();
    let mut extra = Vec::new();

    // Act
    state.update(0, 10.0, 20.0, &mut first);
    state.update(0b001, 30.0, 40.0, &mut press);
    state.update(0b110, 30.0, 40.0, &mut swap);
    state.update(0b1_1110, 30.0, 40.0, &mut extra);

    // Assert
    let button = |button, down| RawEvent::Button {
        button,
        x: 30.0,
        y: 40.0,
        down,
    };
    assert_eq!(first, vec![RawEvent::PointerMove { x: 10.0, y: 20.0 }]);
    assert_eq!(
        press,
        vec![
            RawEvent::PointerMove { x: 30.0, y: 40.0 },
            button(RawButton::Left, true)
        ]
    );
    assert_eq!(
        swap,
        vec![
            button(RawButton::Left, false),
            button(RawButton::Right, true),
            button(RawButton::Middle, true),
        ]
    );
    assert_eq!(
        extra,
        vec![
            button(RawButton::Other, true),
            button(RawButton::Other, true)
        ]
    );
}

#[test]
fn pointer_state_skips_unchanged_move() {
    // Arrange
    let mut state = PointerState::default();
    let mut first = Vec::new();
    let mut same = Vec::new();
    let mut press = Vec::new();

    // Act
    state.update(0, 5.0, 5.0, &mut first);
    state.update(0, 5.0, 5.0, &mut same);
    state.update(0b1, 5.0, 5.0, &mut press);

    // Assert
    assert_eq!(first, vec![RawEvent::PointerMove { x: 5.0, y: 5.0 }]);
    assert!(same.is_empty(), "{same:?}");
    assert_eq!(
        press,
        vec![RawEvent::Button {
            button: RawButton::Left,
            x: 5.0,
            y: 5.0,
            down: true
        }]
    );
}

#[test]
fn wheel_delta_120_is_one_notch() {
    // Arrange
    let forward = wparam(0, 120);
    let back = wparam(0, (-120i16).cast_unsigned());

    // Act
    let (fx, fy) = wheel_amounts(wheel(WM_MOUSEWHEEL, forward));
    let (bx, by) = wheel_amounts(wheel(WM_MOUSEWHEEL, back));

    // Assert
    assert!(close(WHEEL_DELTA, 120.0));
    assert!(close(fx, 0.0) && close(fy, 1.0), "({fx}, {fy})");
    assert!(close(bx, 0.0) && close(by, -1.0), "({bx}, {by})");
}

#[test]
fn wheel_horizontal_sign_matches_x11() {
    // Arrange: tilt right is positive on Windows, negative on X11.
    let right = wparam(0, 120);
    let left = wparam(0, (-240i16).cast_unsigned());

    // Act
    let (rx, ry) = wheel_amounts(wheel(WM_MOUSEHWHEEL, right));
    let (lx, ly) = wheel_amounts(wheel(WM_MOUSEHWHEEL, left));

    // Assert
    assert!(close(rx, -1.0) && close(ry, 0.0), "({rx}, {ry})");
    assert!(close(lx, 2.0) && close(ly, 0.0), "({lx}, {ly})");
}

#[test]
fn touchpad_wheel_fractions_add_up() {
    // Arrange: a precision touchpad sends 30 + 30 + 60.
    let deltas = [30u16, 30, 60];

    // Act
    let total: f32 = deltas
        .iter()
        .map(|&delta| wheel_amounts(wheel(WM_MOUSEWHEEL, wparam(0, delta))).1)
        .sum();
    let (_, quarter) = wheel_amounts(wheel(WM_MOUSEWHEEL, wparam(0, 30)));

    // Assert
    assert!(close(quarter, 0.25), "{quarter}");
    assert!(close(total, 1.0), "{total}");
}

#[test]
fn wheel_ignores_other_messages() {
    // Arrange
    let notch = wparam(0, 120);

    // Act / Assert
    assert_eq!(wheel(WM_POINTERUPDATE, notch), None);
    assert_eq!(wheel(WM_KEYDOWN, notch), None);
    assert_eq!(wheel(WM_MOUSEWHEEL, wparam(0x0008, 0)), None);
    assert_eq!(wheel(WM_MOUSEHWHEEL, 0), None);
}

// --- T191: pen and clipboard ---------------------------------------------

/// One pen sample at screen `(x, y)`.
fn pen(x: i32, y: i32, pressure: u32, contact: bool) -> PenSample {
    PenSample {
        x,
        y,
        pressure,
        contact,
        barrel: false,
    }
}

/// The `PointerMove` positions of `events`, in order.
fn moves(events: &[RawEvent]) -> Vec<(f32, f32)> {
    events
        .iter()
        .filter_map(|event| {
            if let RawEvent::PointerMove { x, y } = *event {
                Some((x, y))
            } else {
                None
            }
        })
        .collect()
}

fn tablet(x: f32, y: f32, pressure: f32) -> RawEvent {
    RawEvent::Tablet { x, y, pressure }
}

fn button(button: RawButton, x: f32, y: f32, down: bool) -> RawEvent {
    RawEvent::Button { button, x, y, down }
}

/// A little-endian `u32` of `bytes` at `at`.
fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// A little-endian `u16` of `bytes` at `at`.
fn le16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

#[test]
fn pen_pressure_1024_maps_to_one() {
    assert_eq!(PEN_PRESSURE_MAX, 1024);
    assert!(close(pen_pressure(1024), 1.0));
    assert!(close(pen_pressure(512), 0.5));
    assert!(close(pen_pressure(256), 0.25));
}

#[test]
fn pen_pressure_zero_is_zero() {
    assert!(pen_pressure(0).abs() < f32::EPSILON);
}

#[test]
fn pen_pressure_above_1024_is_clamped() {
    assert!(close(pen_pressure(1025), 1.0));
    assert!(close(pen_pressure(u32::MAX), 1.0));
}

#[test]
fn pen_history_is_reported_oldest_first() {
    // Arrange: Windows returns the newest sample first.
    let mut state = PenState::default();
    let newest_first = [
        pen(30, 0, 0, false),
        pen(20, 0, 0, false),
        pen(10, 0, 0, false),
    ];
    let mut out = Vec::new();

    // Act
    state.history(&newest_first, (0, 0), &mut out);

    // Assert
    assert_eq!(moves(&out), vec![(10.0, 0.0), (20.0, 0.0), (30.0, 0.0)]);
    assert_eq!(
        out,
        vec![
            tablet(10.0, 0.0, 0.0),
            RawEvent::PointerMove { x: 10.0, y: 0.0 },
            tablet(20.0, 0.0, 0.0),
            RawEvent::PointerMove { x: 20.0, y: 0.0 },
            tablet(30.0, 0.0, 0.0),
            RawEvent::PointerMove { x: 30.0, y: 0.0 },
        ]
    );
}

#[test]
fn pen_history_keeps_every_sample_even_unmoved() {
    // Arrange: in contact already, so no button events.
    let mut state = PenState::default();
    let mut out = Vec::new();
    state.history(&[pen(5, 5, 512, true)], (0, 0), &mut out);
    out.clear();
    let newest_first = [
        pen(5, 5, 1024, true),
        pen(5, 5, 768, true),
        pen(5, 5, 512, true),
    ];

    // Act
    state.history(&newest_first, (0, 0), &mut out);

    // Assert
    assert_eq!(
        out,
        vec![
            tablet(5.0, 5.0, 0.5),
            RawEvent::PointerMove { x: 5.0, y: 5.0 },
            tablet(5.0, 5.0, 0.75),
            RawEvent::PointerMove { x: 5.0, y: 5.0 },
            tablet(5.0, 5.0, 1.0),
            RawEvent::PointerMove { x: 5.0, y: 5.0 },
        ]
    );
}

#[test]
fn pen_sample_is_relative_to_the_client_origin() {
    // Arrange: the client area starts at screen (100, 200).
    let mut state = PenState::default();
    let mut out = Vec::new();

    // Act
    state.history(&[pen(130, 250, 0, false)], (100, 200), &mut out);

    // Assert
    assert_eq!(
        out,
        vec![
            tablet(30.0, 50.0, 0.0),
            RawEvent::PointerMove { x: 30.0, y: 50.0 },
        ]
    );
}

#[test]
fn pen_contact_change_is_a_left_button_after_its_tablet() {
    // Arrange
    let mut state = PenState::default();
    let mut down = Vec::new();
    let mut up = Vec::new();

    // Act
    state.history(&[pen(5, 6, 512, true)], (0, 0), &mut down);
    state.history(&[pen(7, 8, 0, false)], (0, 0), &mut up);

    // Assert
    assert_eq!(
        down,
        vec![
            tablet(5.0, 6.0, 0.5),
            RawEvent::PointerMove { x: 5.0, y: 6.0 },
            tablet(5.0, 6.0, 0.5),
            button(RawButton::Left, 5.0, 6.0, true),
        ]
    );
    assert_eq!(
        up,
        vec![
            tablet(7.0, 8.0, 0.0),
            RawEvent::PointerMove { x: 7.0, y: 8.0 },
            tablet(7.0, 8.0, 0.0),
            button(RawButton::Left, 7.0, 8.0, false),
        ]
    );
}

#[test]
fn pen_hover_reports_zero_pressure() {
    // Arrange: a hovering pen may still report a pressure.
    let mut state = PenState::default();
    let mut out = Vec::new();

    // Act
    state.history(&[pen(1, 2, 700, false)], (0, 0), &mut out);

    // Assert
    assert_eq!(
        out,
        vec![
            tablet(1.0, 2.0, 0.0),
            RawEvent::PointerMove { x: 1.0, y: 2.0 }
        ]
    );
}

#[test]
fn pen_barrel_change_is_a_right_button() {
    // Arrange
    let mut state = PenState::default();
    let pressed = PenSample {
        barrel: true,
        ..pen(3, 4, 0, false)
    };
    let mut down = Vec::new();
    let mut up = Vec::new();

    // Act
    state.history(&[pressed], (0, 0), &mut down);
    state.history(&[pen(3, 4, 0, false)], (0, 0), &mut up);

    // Assert
    assert_eq!(
        down,
        vec![
            tablet(3.0, 4.0, 0.0),
            RawEvent::PointerMove { x: 3.0, y: 4.0 },
            tablet(3.0, 4.0, 0.0),
            button(RawButton::Right, 3.0, 4.0, true),
        ]
    );
    assert_eq!(up.last(), Some(&button(RawButton::Right, 3.0, 4.0, false)));
    assert!(!up.iter().any(|event| matches!(
        event,
        RawEvent::Button {
            button: RawButton::Left,
            ..
        }
    )));
}

#[test]
fn pen_state_reset_forgets_contact() {
    // Arrange: the pen is down, then capture is lost.
    let mut state = PenState::default();
    let mut out = Vec::new();
    state.history(&[pen(5, 6, 512, true)], (0, 0), &mut out);
    state.reset();
    out.clear();

    // Act: the next contact sample is a new press.
    state.history(&[pen(5, 6, 512, true)], (0, 0), &mut out);

    // Assert
    assert_eq!(out.last(), Some(&button(RawButton::Left, 5.0, 6.0, true)));
}

#[test]
fn pen_device_name_stops_at_the_nul() {
    // Arrange
    let mut product: Vec<u16> = "Wacom Pen ∑".encode_utf16().collect();
    product.push(0);
    product.extend("garbage".encode_utf16());

    // Act / Assert
    assert_eq!(pen_device_name(&product), "Wacom Pen ∑");
}

#[test]
fn pen_device_name_empty_is_windows_ink_pen() {
    assert_eq!(pen_device_name(&[]), "Windows Ink pen");
    assert_eq!(pen_device_name(&[0, 0x41]), "Windows Ink pen");
}

/// A 2×2 image: top row (10,20,30,0) (40,50,60,64), bottom row
/// (70,80,90,128) (100,110,120,255).
const RGBA_2X2: [u8; 16] = [
    10, 20, 30, 0, 40, 50, 60, 64, //
    70, 80, 90, 128, 100, 110, 120, 255,
];

#[test]
fn dibv5_from_rgba_keeps_alpha_and_row_order() {
    // Act
    let Some(dib) = dibv5_from_rgba(2, 2, &RGBA_2X2) else {
        panic!("a 2×2 RGBA image converts");
    };

    // Assert: BGRA, straight alpha, the bottom row first.
    assert_eq!(dib.len(), 124 + 16);
    assert_eq!(
        &dib[124..],
        &[
            90, 80, 70, 128, 120, 110, 100, 255, //
            30, 20, 10, 0, 60, 50, 40, 64,
        ]
    );
}

#[test]
fn dibv5_header_is_v5_bitfields_srgb() {
    // Act
    let Some(dib) = dibv5_from_rgba(2, 2, &RGBA_2X2) else {
        panic!("a 2×2 RGBA image converts");
    };

    // Assert
    assert_eq!(le32(&dib, 0), 124, "bV5Size");
    assert_eq!(le32(&dib, 4), 2, "bV5Width");
    assert_eq!(le32(&dib, 8), 2, "bV5Height (positive: bottom-up)");
    assert_eq!(le16(&dib, 12), 1, "bV5Planes");
    assert_eq!(le16(&dib, 14), 32, "bV5BitCount");
    assert_eq!(le32(&dib, 16), 3, "bV5Compression BI_BITFIELDS");
    assert_eq!(le32(&dib, 20), 16, "bV5SizeImage");
    assert_eq!(le32(&dib, 40), 0x00FF_0000, "red mask");
    assert_eq!(le32(&dib, 44), 0x0000_FF00, "green mask");
    assert_eq!(le32(&dib, 48), 0x0000_00FF, "blue mask");
    assert_eq!(le32(&dib, 52), 0xFF00_0000, "alpha mask");
    assert_eq!(le32(&dib, 56), 0x7352_4742, "LCS_sRGB");
    assert_eq!(le32(&dib, 108), 4, "LCS_GM_IMAGES");
    for at in (24..40).chain(60..108).chain(112..124) {
        assert_eq!(dib[at], 0, "byte {at}");
    }
}

#[test]
fn dibv5_from_rgba_rejects_a_wrong_length() {
    assert_eq!(dibv5_from_rgba(2, 2, &RGBA_2X2[..15]), None);
    assert_eq!(dibv5_from_rgba(2, 2, &[0; 20]), None);
    assert_eq!(dibv5_from_rgba(u32::MAX, u32::MAX, &RGBA_2X2), None);
}

#[test]
fn dibv5_from_rgba_rejects_zero_size() {
    assert_eq!(dibv5_from_rgba(0, 2, &[]), None);
    assert_eq!(dibv5_from_rgba(2, 0, &[]), None);
}
