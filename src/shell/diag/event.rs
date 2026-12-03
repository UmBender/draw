//! Flight recorder records and the privacy rules for keys (ADR-T47-1).
//!
//! A [`Record`] is small and `Copy`, so recording never allocates. Its
//! text form (one line, at most [`MAX_LINE`] bytes) is made only when a
//! dump or a `trace` log is written. Plain text keys are [`KeyTag::Text`]
//! and characters are only a [`CharClass`]: nothing a user typed can be
//! read back.

use std::fmt;

pub use draw_sys::platform::Device;
use draw_sys::platform::{BackendEvent, RawKey, RawMods};

use crate::core::command::Tool;
use crate::core::input::PointerButton;

/// Longest text form of a [`Record`], in bytes.
pub const MAX_LINE: usize = 96;

/// A key as recorded by the app: named keys and shortcuts keep their code,
/// plain text keys do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyTag {
    /// A letter, digit, punctuation or space key without `Ctrl` or `Alt`.
    Text,
    /// Any other key, or a text key held with `Ctrl` or `Alt`.
    Named(RawKey),
}

/// A `wl_keyboard.key` code as recorded: the same rule as [`KeyTag`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKey {
    /// A text key without `Ctrl` or `Alt`.
    Text,
    /// The evdev scancode of any other key.
    Code(u16),
}

/// What kind of character a char event carried, without the character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharClass {
    /// An alphabetic character.
    Letter,
    /// A decimal digit.
    Digit,
    /// A space.
    Space,
    /// ASCII punctuation or a symbol.
    Punct,
    /// Anything else (control characters, other scripts' marks, …).
    Other,
}

/// What a drawn frame re-rendered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameKind {
    /// The overlay only.
    Overlay,
    /// New shapes onto the cached layer.
    Append,
    /// The cached layer moved and scaled.
    Moved,
    /// The whole document layer.
    Full,
}

/// Something that should not happen; logged and dumped (ADR-T47-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Anomaly {
    /// A key went down again while held, without a repeat flag.
    HeldKeyPressedAgain,
    /// One key press delivered more than one character.
    CharsPerPress,
    /// One wake of the key repeat timer had more than two expirations.
    RepeatBurst,
    /// A second `wl_keyboard` was created in one session.
    KeyboardRecreated,
    /// The backend dropped events before the app took them.
    BackendOverflow,
}

impl Anomaly {
    /// Every anomaly, in [`Anomaly::index`] order.
    pub const ALL: [Self; 5] = [
        Self::HeldKeyPressedAgain,
        Self::CharsPerPress,
        Self::RepeatBurst,
        Self::KeyboardRecreated,
        Self::BackendOverflow,
    ];

    /// Number of anomalies.
    pub const COUNT: usize = Self::ALL.len();

    /// Position in [`Anomaly::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::HeldKeyPressedAgain => 0,
            Self::CharsPerPress => 1,
            Self::RepeatBurst => 2,
            Self::KeyboardRecreated => 3,
            Self::BackendOverflow => 4,
        }
    }

    /// A few words for logs and dumps.
    #[must_use]
    pub const fn describe(self) -> &'static str {
        match self {
            Self::HeldKeyPressedAgain => "held key pressed again",
            Self::CharsPerPress => "several chars for one key press",
            Self::RepeatBurst => "key repeat burst",
            Self::KeyboardRecreated => "keyboard re-created",
            Self::BackendOverflow => "backend queue overflow",
        }
    }

    /// A short name for a dump file.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::HeldKeyPressedAgain => "held-key",
            Self::CharsPerPress => "chars-per-press",
            Self::RepeatBurst => "repeat-burst",
            Self::KeyboardRecreated => "keyboard-recreated",
            Self::BackendOverflow => "backend-overflow",
        }
    }
}

/// One thing the flight recorder keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The recorder started.
    Start,
    /// `wl_seat.capabilities`.
    Capabilities {
        /// The seat has a keyboard.
        keyboard: bool,
        /// The seat has a pointer.
        pointer: bool,
        /// The seat has a touch screen.
        touch: bool,
    },
    /// The backend created a seat device.
    DeviceCreated(Device),
    /// The backend released a seat device.
    DeviceReleased(Device),
    /// The window got keyboard focus.
    KeyboardEnter,
    /// The window lost keyboard focus.
    KeyboardLeave,
    /// `wl_keyboard.key`.
    WlKey {
        /// The key, by the privacy rule.
        key: BackendKey,
        /// 0 released, 1 pressed, 2 repeated by the compositor.
        state: u8,
    },
    /// `wl_keyboard.repeat_info`.
    RepeatInfo {
        /// Repeats per second.
        rate: i32,
        /// Delay before the first repeat.
        delay_ms: i32,
    },
    /// The key repeat timer woke the loop.
    RepeatTimer {
        /// Expirations since the last read, saturated.
        expirations: u32,
    },
    /// A new keymap.
    Keymap,
    /// A keymap event with no usable keymap; the last one stays.
    KeymapIgnored {
        /// `wl_keyboard.keymap_format`; 0 is `no_keymap`.
        format: u32,
        /// Size of the keymap in bytes.
        size: u32,
    },
    /// A tablet tool was added.
    ToolAdded,
    /// A tablet tool was removed.
    ToolRemoved,
    /// A tablet tool came into proximity.
    ProximityIn,
    /// A tablet tool left proximity.
    ProximityOut,
    /// The display connection failed.
    ProtocolError {
        /// `wl_display_get_error`.
        errno: i32,
    },
    /// The backend queue dropped events.
    BackendDropped {
        /// How many, saturated.
        count: u32,
    },
    /// A key went down, as the app saw it.
    KeyDown {
        /// The key, by the privacy rule.
        key: KeyTag,
        /// The platform marked it as a repeat.
        repeat: bool,
    },
    /// A key went up.
    KeyUp {
        /// The key, by the privacy rule.
        key: KeyTag,
    },
    /// A character arrived.
    Char {
        /// Its class only.
        class: CharClass,
        /// The platform marked it as a repeat.
        repeat: bool,
    },
    /// A pointer button went down.
    PointerDown(PointerButton),
    /// A pointer button went up.
    PointerUp(PointerButton),
    /// A wheel notch or scroll.
    Wheel,
    /// Pointer moves in one frame.
    PointerMoves {
        /// How many, saturated.
        count: u32,
    },
    /// A frame re-rendered something (ADR-T200-1).
    Frame {
        /// What it re-rendered.
        kind: FrameKind,
        /// CPU time of the frame in microseconds, saturated: rendering,
        /// overlay and command submission.
        micros: u32,
        /// Time in the platform's present and wait for the next frame, in
        /// microseconds, saturated.
        present: u32,
        /// Shapes in the document.
        shapes: u32,
        /// Zoom in thousandths: `1000` is 100 %.
        zoom: u32,
    },
    /// The user dropped a numbered mark (ADR-T200-1).
    Mark(u32),
    /// The pointer tool changed.
    Tool(Tool),
    /// The document revision changed (an edit, undo or redo).
    Revision(u32),
    /// Input arrived after a long gap.
    Idle {
        /// Length of the gap.
        secs: u32,
    },
    /// A detector fired.
    Anomaly(Anomaly),
    /// The user asked for a dump.
    DumpRequested,
}

impl Event {
    /// Whether the event is user input (for the idle detector).
    #[must_use]
    pub const fn is_input(&self) -> bool {
        matches!(
            self,
            Self::KeyDown { .. }
                | Self::KeyUp { .. }
                | Self::Char { .. }
                | Self::PointerDown(_)
                | Self::PointerUp(_)
                | Self::Wheel
                | Self::PointerMoves { .. }
        )
    }
}

/// An [`Event`] and when it happened, in microseconds since the recorder
/// started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record {
    /// Microseconds since the recorder started.
    pub micros: u64,
    /// The event.
    pub event: Event,
}

impl fmt::Display for KeyTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text => f.write_str("text"),
            Self::Named(code) => write!(f, "{code:?}"),
        }
    }
}

impl fmt::Display for BackendKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text => f.write_str("text"),
            Self::Code(code) => write!(f, "code {code}"),
        }
    }
}

impl CharClass {
    /// The class's name in a record.
    const fn name(self) -> &'static str {
        match self {
            Self::Letter => "letter",
            Self::Digit => "digit",
            Self::Space => "space",
            Self::Punct => "punct",
            Self::Other => "other",
        }
    }
}

impl FrameKind {
    /// Every kind, in [`FrameKind::index`] order.
    pub const ALL: [Self; 4] = [Self::Overlay, Self::Append, Self::Moved, Self::Full];

    /// Number of kinds.
    pub const COUNT: usize = Self::ALL.len();

    /// Position in [`FrameKind::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Overlay => 0,
            Self::Append => 1,
            Self::Moved => 2,
            Self::Full => 3,
        }
    }

    /// The kind's name in a record.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Overlay => "overlay",
            Self::Append => "append",
            Self::Moved => "moved",
            Self::Full => "full",
        }
    }
}

/// The name of a seat device in a record.
const fn device_name(device: Device) -> &'static str {
    match device {
        Device::Keyboard => "keyboard",
        Device::Pointer => "pointer",
        Device::Touch => "touch",
    }
}

/// Microseconds shown as milliseconds with three decimals: `1.234`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Millis(pub u32);

impl fmt::Display for Millis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{:03}", self.0 / 1000, self.0 % 1000)
    }
}

/// A zoom in thousandths as a whole percent, rounded half up.
#[must_use]
pub const fn zoom_percent(zoom: u32) -> u32 {
    zoom.saturating_add(5) / 10
}

/// `" repeat"` for a repeat, else nothing.
const fn repeat_suffix(repeat: bool) -> &'static str {
    if repeat { " repeat" } else { "" }
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Start => f.write_str("start"),
            Self::Capabilities {
                keyboard,
                pointer,
                touch,
            } => {
                f.write_str("seat")?;
                for (has, name) in [
                    (keyboard, "keyboard"),
                    (pointer, "pointer"),
                    (touch, "touch"),
                ] {
                    if has {
                        write!(f, " {name}")?;
                    }
                }
                if !(keyboard || pointer || touch) {
                    f.write_str(" none")?;
                }
                Ok(())
            }
            Self::DeviceCreated(device) => write!(f, "device created {}", device_name(device)),
            Self::DeviceReleased(device) => write!(f, "device released {}", device_name(device)),
            Self::KeyboardEnter => f.write_str("focus in"),
            Self::KeyboardLeave => f.write_str("focus out"),
            Self::WlKey { key, state } => {
                let state = match state {
                    0 => "up",
                    1 => "down",
                    2 => "repeat",
                    _ => "state?",
                };
                write!(f, "wl-key {key} {state}")
            }
            Self::RepeatInfo { rate, delay_ms } => {
                write!(f, "repeat info {rate}/s after {delay_ms} ms")
            }
            Self::RepeatTimer { expirations } => write!(f, "repeat timer x{expirations}"),
            Self::Keymap => f.write_str("keymap"),
            Self::KeymapIgnored { format, size } => {
                write!(f, "keymap ignored format {format} size {size}")
            }
            Self::ToolAdded => f.write_str("tablet tool added"),
            Self::ToolRemoved => f.write_str("tablet tool removed"),
            Self::ProximityIn => f.write_str("pen in"),
            Self::ProximityOut => f.write_str("pen out"),
            Self::ProtocolError { errno } => write!(f, "protocol error errno {errno}"),
            Self::BackendDropped { count } => write!(f, "backend dropped {count}"),
            Self::KeyDown { key, repeat } => {
                write!(f, "key-down {key}{}", repeat_suffix(repeat))
            }
            Self::KeyUp { key } => write!(f, "key-up {key}"),
            Self::Char { class, repeat } => {
                write!(f, "char {}{}", class.name(), repeat_suffix(repeat))
            }
            Self::PointerDown(button) => write!(f, "pointer-down {button:?}"),
            Self::PointerUp(button) => write!(f, "pointer-up {button:?}"),
            Self::Wheel => f.write_str("wheel"),
            Self::PointerMoves { count } => write!(f, "moves {count}"),
            Self::Frame {
                kind,
                micros,
                present,
                shapes,
                zoom,
            } => write!(
                f,
                "frame {} {}+{} ms {shapes} shapes zoom {}%",
                kind.name(),
                Millis(micros),
                Millis(present),
                zoom_percent(zoom)
            ),
            Self::Mark(number) => write!(f, "mark {number}"),
            Self::Tool(tool) => write!(f, "tool {tool:?}"),
            Self::Revision(revision) => write!(f, "revision {revision}"),
            Self::Idle { secs } => write!(f, "idle {secs} s"),
            Self::Anomaly(anomaly) => write!(f, "anomaly: {}", anomaly.describe()),
            Self::DumpRequested => f.write_str("dump requested"),
        }
    }
}

impl fmt::Display for Record {
    /// `<seconds>.<micros> <event>`, one line.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:>8}.{:06} {}",
            self.micros / 1_000_000,
            self.micros % 1_000_000,
            self.event
        )
    }
}

/// The recorded form of a key `code` pressed with `mods`.
#[must_use]
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "only the text keys are hidden; ADR-T131-1"
)]
pub fn key_tag(code: RawKey, mods: RawMods) -> KeyTag {
    // Letters, digits, space and the brackets are text; `Other` holds an
    // X11 keysym (ADR-T162-1): printable ASCII, the two "world" keys and
    // the keypad's digits and operators.
    let text = match code {
        RawKey::Letter(_)
        | RawKey::Digit(_)
        | RawKey::Space
        | RawKey::BracketLeft
        | RawKey::BracketRight => true,
        RawKey::Other(sym) => {
            matches!(sym, 0x0020..=0x0060 | 0x0100..=0x0101 | 0xffaa..=0xffb9 | 0xffbd)
        }
        _ => false,
    };
    if text && !mods.ctrl && !mods.alt {
        KeyTag::Text
    } else {
        KeyTag::Named(code)
    }
}

/// The recorded form of a `wl_keyboard.key` evdev `code`.
#[must_use]
pub fn backend_key(code: u32, ctrl: bool, alt: bool) -> BackendKey {
    // evdev: digits to `=`, `q` to `]`, `a` to `` ` ``, `\` to `/`, keypad
    // `*`, space, the keypad block, the 102nd key, keypad `/`, `=` and `,`.
    let text = matches!(
        code,
        2..=13 | 16..=27 | 30..=41 | 43..=53 | 55 | 57 | 71..=83 | 86 | 98 | 117 | 121
    );
    if text && !ctrl && !alt {
        BackendKey::Text
    } else {
        BackendKey::Code(u16::try_from(code).unwrap_or(u16::MAX))
    }
}

/// The class of `ch`.
#[must_use]
pub fn char_class(ch: char) -> CharClass {
    if ch.is_alphabetic() {
        CharClass::Letter
    } else if ch.is_numeric() {
        CharClass::Digit
    } else if ch == ' ' {
        CharClass::Space
    } else if ch.is_control() || ch.is_whitespace() {
        CharClass::Other
    } else {
        CharClass::Punct
    }
}

/// The record of a backend event, with keys by the privacy rule.
#[must_use]
pub fn from_backend(event: BackendEvent) -> Event {
    match event {
        BackendEvent::Capabilities {
            keyboard,
            pointer,
            touch,
        } => Event::Capabilities {
            keyboard,
            pointer,
            touch,
        },
        BackendEvent::DeviceCreated(device) => Event::DeviceCreated(device),
        BackendEvent::DeviceReleased(device) => Event::DeviceReleased(device),
        BackendEvent::KeyboardEnter => Event::KeyboardEnter,
        BackendEvent::KeyboardLeave => Event::KeyboardLeave,
        BackendEvent::Key {
            code,
            state,
            ctrl,
            alt,
        } => Event::WlKey {
            key: backend_key(code, ctrl, alt),
            state: u8::try_from(state).unwrap_or(u8::MAX),
        },
        BackendEvent::RepeatInfo { rate, delay } => Event::RepeatInfo {
            rate,
            delay_ms: delay,
        },
        BackendEvent::RepeatTimer { expirations } => Event::RepeatTimer {
            expirations: u32::try_from(expirations).unwrap_or(u32::MAX),
        },
        BackendEvent::Keymap => Event::Keymap,
        BackendEvent::KeymapIgnored { format, size } => Event::KeymapIgnored { format, size },
        BackendEvent::ToolAdded => Event::ToolAdded,
        BackendEvent::ToolRemoved => Event::ToolRemoved,
        BackendEvent::ProximityIn => Event::ProximityIn,
        BackendEvent::ProximityOut => Event::ProximityOut,
        BackendEvent::ProtocolError { errno } => Event::ProtocolError { errno },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::command::Tool;
    use crate::core::input::PointerButton;
    use crate::shell::input_map::test_keys::KeyCode;
    use draw_sys::platform::{BackendEvent, Device, RawMods as KeyMods};

    fn mods(shift: bool, ctrl: bool, alt: bool) -> KeyMods {
        KeyMods { shift, ctrl, alt }
    }

    const NONE: KeyMods = KeyMods {
        shift: false,
        ctrl: false,
        alt: false,
    };

    #[test]
    fn record_is_at_most_32_bytes() {
        // Arrange / Act / Assert
        assert!(std::mem::size_of::<Record>() <= 32);
    }

    #[test]
    fn key_tag_plain_letter_is_text() {
        // Arrange
        let codes = [
            KeyCode::A,
            KeyCode::Z,
            KeyCode::Key5,
            KeyCode::Space,
            KeyCode::Comma,
            KeyCode::GraveAccent,
            KeyCode::Kp7,
            KeyCode::KpAdd,
        ];

        for code in codes {
            // Act / Assert
            assert_eq!(key_tag(code, NONE), KeyTag::Text, "{code:?}");
        }
    }

    #[test]
    fn key_tag_shift_letter_is_text() {
        // Arrange / Act / Assert
        assert_eq!(key_tag(KeyCode::A, mods(true, false, false)), KeyTag::Text);
    }

    #[test]
    fn key_tag_ctrl_or_alt_letter_is_named() {
        // Arrange / Act / Assert
        assert_eq!(
            key_tag(KeyCode::Z, mods(false, true, false)),
            KeyTag::Named(KeyCode::Z)
        );
        assert_eq!(
            key_tag(KeyCode::Z, mods(true, false, true)),
            KeyTag::Named(KeyCode::Z)
        );
    }

    #[test]
    fn key_tag_named_key_keeps_code() {
        // Arrange
        let codes = [
            KeyCode::Escape,
            KeyCode::Enter,
            KeyCode::Left,
            KeyCode::Backspace,
            KeyCode::LeftShift,
            KeyCode::F5,
            KeyCode::Tab,
        ];

        for code in codes {
            // Act / Assert
            assert_eq!(key_tag(code, NONE), KeyTag::Named(code));
        }
    }

    #[test]
    fn backend_key_text_codes_are_hidden() {
        // Arrange: evdev codes of digits, letters, punctuation, space and
        // the keypad.
        for code in [2, 13, 16, 27, 30, 41, 44, 53, 57, 71, 83, 86] {
            // Act / Assert
            assert_eq!(backend_key(code, false, false), BackendKey::Text, "{code}");
        }
    }

    #[test]
    fn backend_key_with_ctrl_keeps_code() {
        // Arrange / Act / Assert
        assert_eq!(backend_key(44, true, false), BackendKey::Code(44));
        assert_eq!(backend_key(44, false, true), BackendKey::Code(44));
        // Esc, Enter, Left Ctrl and F1 are not text.
        for code in [1, 28, 29, 59] {
            assert_eq!(
                backend_key(code, false, false),
                BackendKey::Code(code as u16)
            );
        }
    }

    #[test]
    fn char_class_hides_character() {
        // Arrange
        let cases = [
            ('a', CharClass::Letter),
            ('Z', CharClass::Letter),
            ('é', CharClass::Letter),
            ('7', CharClass::Digit),
            (' ', CharClass::Space),
            (',', CharClass::Punct),
            ('\u{7}', CharClass::Other),
        ];

        let line = |ch| {
            Record {
                micros: 0,
                event: Event::Char {
                    class: char_class(ch),
                    repeat: false,
                },
            }
            .to_string()
        };

        for (ch, class) in cases {
            // Act / Assert
            assert_eq!(char_class(ch), class, "{ch:?}");
        }
        // Characters of one class leave the same record.
        assert_eq!(line('q'), line('Z'));
        assert_eq!(line('1'), line('9'));
        assert_eq!(line(','), line('#'));
    }

    #[test]
    fn backend_event_maps_every_kind() {
        // Arrange
        let cases = [
            (
                BackendEvent::Capabilities {
                    keyboard: true,
                    pointer: false,
                    touch: true,
                },
                Event::Capabilities {
                    keyboard: true,
                    pointer: false,
                    touch: true,
                },
            ),
            (
                BackendEvent::DeviceCreated(Device::Keyboard),
                Event::DeviceCreated(Device::Keyboard),
            ),
            (
                BackendEvent::DeviceReleased(Device::Touch),
                Event::DeviceReleased(Device::Touch),
            ),
            (BackendEvent::KeyboardEnter, Event::KeyboardEnter),
            (BackendEvent::KeyboardLeave, Event::KeyboardLeave),
            (
                BackendEvent::Key {
                    code: 30,
                    state: 1,
                    ctrl: false,
                    alt: false,
                },
                Event::WlKey {
                    key: BackendKey::Text,
                    state: 1,
                },
            ),
            (
                BackendEvent::Key {
                    code: 1,
                    state: 0,
                    ctrl: false,
                    alt: false,
                },
                Event::WlKey {
                    key: BackendKey::Code(1),
                    state: 0,
                },
            ),
            (
                BackendEvent::RepeatInfo {
                    rate: 25,
                    delay: 600,
                },
                Event::RepeatInfo {
                    rate: 25,
                    delay_ms: 600,
                },
            ),
            (
                BackendEvent::RepeatTimer {
                    expirations: u64::MAX,
                },
                Event::RepeatTimer {
                    expirations: u32::MAX,
                },
            ),
            (BackendEvent::Keymap, Event::Keymap),
            (
                BackendEvent::KeymapIgnored { format: 0, size: 7 },
                Event::KeymapIgnored { format: 0, size: 7 },
            ),
            (BackendEvent::ToolAdded, Event::ToolAdded),
            (BackendEvent::ToolRemoved, Event::ToolRemoved),
            (BackendEvent::ProximityIn, Event::ProximityIn),
            (BackendEvent::ProximityOut, Event::ProximityOut),
            (
                BackendEvent::ProtocolError { errno: 71 },
                Event::ProtocolError { errno: 71 },
            ),
        ];

        for (backend, expected) in cases {
            // Act / Assert
            assert_eq!(from_backend(backend), expected);
        }
    }

    #[test]
    fn frame_line_names_zoom_cpu_and_present() {
        // Arrange
        let frame = Event::Frame {
            kind: FrameKind::Full,
            micros: 1234,
            present: 500,
            shapes: 9,
            zoom: 250,
        };
        let rounded = Event::Frame {
            kind: FrameKind::Overlay,
            micros: 16_000,
            present: 0,
            shapes: 0,
            zoom: 1255,
        };

        // Act
        let line = frame.to_string();

        // Assert
        assert_eq!(line, "frame full 1.234+0.500 ms 9 shapes zoom 25%");
        assert_eq!(
            rounded.to_string(),
            "frame overlay 16.000+0.000 ms 0 shapes zoom 126%"
        );
        assert_eq!(Event::Mark(3).to_string(), "mark 3");
    }

    #[test]
    fn keymap_ignored_line_names_format_and_size() {
        // Arrange
        let event = Event::KeymapIgnored { format: 0, size: 0 };

        // Act
        let line = event.to_string();

        // Assert
        assert_eq!(line, "keymap ignored format 0 size 0");
    }

    #[test]
    fn every_record_line_fits_96_bytes() {
        // Arrange: every event, with its widest values.
        let events = [
            Event::Start,
            Event::Capabilities {
                keyboard: true,
                pointer: true,
                touch: true,
            },
            Event::DeviceCreated(Device::Keyboard),
            Event::DeviceReleased(Device::Pointer),
            Event::KeyboardEnter,
            Event::KeyboardLeave,
            Event::WlKey {
                key: BackendKey::Code(u16::MAX),
                state: u8::MAX,
            },
            Event::WlKey {
                key: BackendKey::Text,
                state: 2,
            },
            Event::RepeatInfo {
                rate: i32::MIN,
                delay_ms: i32::MIN,
            },
            Event::RepeatTimer {
                expirations: u32::MAX,
            },
            Event::Keymap,
            Event::KeymapIgnored {
                format: u32::MAX,
                size: u32::MAX,
            },
            Event::ToolAdded,
            Event::ToolRemoved,
            Event::ProximityIn,
            Event::ProximityOut,
            Event::ProtocolError { errno: i32::MIN },
            Event::BackendDropped { count: u32::MAX },
            Event::KeyDown {
                key: KeyTag::Named(KeyCode::RightControl),
                repeat: true,
            },
            Event::KeyUp {
                key: KeyTag::Named(KeyCode::PrintScreen),
            },
            Event::Char {
                class: CharClass::Punct,
                repeat: true,
            },
            Event::PointerDown(PointerButton::Middle),
            Event::PointerUp(PointerButton::Right),
            Event::Wheel,
            Event::PointerMoves { count: u32::MAX },
            Event::Frame {
                kind: FrameKind::Overlay,
                micros: u32::MAX,
                present: u32::MAX,
                shapes: u32::MAX,
                zoom: u32::MAX,
            },
            Event::Tool(Tool::Bucket),
            Event::Revision(u32::MAX),
            Event::Idle { secs: u32::MAX },
            Event::Anomaly(Anomaly::HeldKeyPressedAgain),
            Event::DumpRequested,
            Event::Mark(u32::MAX),
        ];

        for event in events {
            // Act
            let line = Record {
                micros: u64::MAX,
                event,
            }
            .to_string();

            // Assert
            assert!(line.len() <= MAX_LINE, "{} bytes: {line}", line.len());
            assert!(!line.contains('\n'), "{line}");
        }
        for anomaly in Anomaly::ALL {
            assert_ne!(anomaly.describe(), "");
        }
    }
}
