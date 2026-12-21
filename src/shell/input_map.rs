//! Translates platform input into core input events.
//!
//! The shell registers a macroquad input subscriber and replays the raw
//! events, as `RawEvent`s, into a [`Collector`] every frame (ADR-T12-1,
//! ADR-T162-1; `platform_mq` translates miniquad's). Unlike
//! macroquad's polled state, this keeps every pointer sample and every click,
//! in arrival order. Raw positions are physical pixels; [`to_logical`] turns
//! them into the logical pixels used by the editor and the renderer.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use draw_sys::platform::{BackendEvent, RawButton, RawEvent, RawKey, RawMods};

use crate::core::command::Command;
use crate::core::geom::Vec2;
use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
use crate::core::keymap::{self, KeyChord};
use crate::shell::diag::detect::KeyWatch;
use crate::shell::diag::event::{Event, char_class, from_backend, key_tag};

/// The editor letter key for `letter`, `None` outside `A..=Z`.
const fn letter_key(letter: char) -> Option<Key> {
    Some(match letter {
        'A' => Key::A,
        'B' => Key::B,
        'C' => Key::C,
        'D' => Key::D,
        'E' => Key::E,
        'F' => Key::F,
        'G' => Key::G,
        'H' => Key::H,
        'I' => Key::I,
        'J' => Key::J,
        'K' => Key::K,
        'L' => Key::L,
        'M' => Key::M,
        'N' => Key::N,
        'O' => Key::O,
        'P' => Key::P,
        'Q' => Key::Q,
        'R' => Key::R,
        'S' => Key::S,
        'T' => Key::T,
        'U' => Key::U,
        'V' => Key::V,
        'W' => Key::W,
        'X' => Key::X,
        'Y' => Key::Y,
        'Z' => Key::Z,
        _ => return None,
    })
}

/// The editor digit key for `digit`, `None` above 9.
const fn digit_key(digit: u8) -> Option<Key> {
    Some(match digit {
        0 => Key::Digit0,
        1 => Key::Digit1,
        2 => Key::Digit2,
        3 => Key::Digit3,
        4 => Key::Digit4,
        5 => Key::Digit5,
        6 => Key::Digit6,
        7 => Key::Digit7,
        8 => Key::Digit8,
        9 => Key::Digit9,
        _ => return None,
    })
}

/// The editor key for a platform key, `None` for keys the editor ignores.
#[must_use]
#[allow(
    clippy::wildcard_enum_match_arm,
    reason = "the modifier keys and `Other` have no editor key; ADR-T131-1"
)]
pub fn map_key(code: RawKey) -> Option<Key> {
    match code {
        RawKey::Letter(letter) => letter_key(letter),
        RawKey::Digit(digit) => digit_key(digit),
        RawKey::Delete => Some(Key::Delete),
        RawKey::Backspace => Some(Key::Backspace),
        RawKey::Escape => Some(Key::Escape),
        RawKey::Space => Some(Key::Space),
        RawKey::Tab => Some(Key::Tab),
        RawKey::BracketLeft => Some(Key::BracketLeft),
        RawKey::BracketRight => Some(Key::BracketRight),
        RawKey::ArrowLeft => Some(Key::ArrowLeft),
        RawKey::ArrowRight => Some(Key::ArrowRight),
        RawKey::ArrowUp => Some(Key::ArrowUp),
        RawKey::ArrowDown => Some(Key::ArrowDown),
        RawKey::Enter => Some(Key::Enter),
        RawKey::Home => Some(Key::Home),
        RawKey::End => Some(Key::End),
        _ => None,
    }
}

/// The editor button for a platform button, `None` for unknown buttons.
#[must_use]
pub fn map_button(button: RawButton) -> Option<PointerButton> {
    match button {
        RawButton::Left => Some(PointerButton::Left),
        RawButton::Middle => Some(PointerButton::Middle),
        RawButton::Right => Some(PointerButton::Right),
        RawButton::Other => None,
    }
}

/// Editor modifiers for the platform's.
#[must_use]
pub const fn map_mods(mods: RawMods) -> Modifiers {
    Modifiers {
        shift: mods.shift,
        ctrl: mods.ctrl,
        alt: mods.alt,
    }
}

/// Whether `event` asks for the system clipboard: a press of exactly
/// `Ctrl+V` while a text edit is open (ADR-T83-1).
#[must_use]
pub fn wants_clipboard(event: &InputEvent, editing: bool) -> bool {
    let paste = KeyChord::ctrl(Key::V);
    editing
        && matches!(event, InputEvent::KeyDown { key, mods } if *key == paste.key && *mods == paste.mods)
}

/// The event for what the clipboard held; `None` when it was empty or
/// unavailable (ADR-T83-1).
#[must_use]
pub fn paste_event(text: Option<String>) -> Option<InputEvent> {
    text.filter(|text| !text.is_empty()).map(InputEvent::Paste)
}

/// Whether `event` asks for a grid from the system clipboard: a press of
/// exactly `Ctrl+Shift+V` with no text edit open (ADR-T84-1).
#[must_use]
pub fn wants_grid_clipboard(event: &InputEvent, editing: bool) -> bool {
    let paste = KeyChord::ctrl_shift(Key::V);
    !editing
        && matches!(event, InputEvent::KeyDown { key, mods } if *key == paste.key && *mods == paste.mods)
}

/// The grid event for what the clipboard held; `None` when it was empty
/// or unavailable (ADR-T84-1).
#[must_use]
pub fn paste_grid_event(text: Option<String>) -> Option<InputEvent> {
    text.filter(|text| !text.is_empty())
        .map(InputEvent::PasteGrid)
}

/// Logical position of physical pixel `(x, y)` at DPI scale `dpi`. A DPI
/// scale that is not finite and positive counts as `1`.
#[must_use]
pub fn to_logical(x: f32, y: f32, dpi: f32) -> Vec2 {
    let scale = if dpi.is_finite() && dpi > 0.0 {
        dpi
    } else {
        1.0
    };
    Vec2::new(x / scale, y / scale)
}

/// Modifier keys currently held, one bit per key so that releasing one side
/// keeps the other held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct HeldMods(u8);

impl HeldMods {
    const LEFT_SHIFT: u8 = 1 << 0;
    const RIGHT_SHIFT: u8 = 1 << 1;
    const LEFT_CTRL: u8 = 1 << 2;
    const RIGHT_CTRL: u8 = 1 << 3;
    const LEFT_ALT: u8 = 1 << 4;
    const RIGHT_ALT: u8 = 1 << 5;
    const SHIFT: u8 = Self::LEFT_SHIFT | Self::RIGHT_SHIFT;
    const CTRL: u8 = Self::LEFT_CTRL | Self::RIGHT_CTRL;
    const ALT: u8 = Self::LEFT_ALT | Self::RIGHT_ALT;

    /// Records a modifier key going down (`true`) or up; other keys are ignored.
    #[allow(
        clippy::wildcard_enum_match_arm,
        reason = "only the six modifier keys matter; ADR-T131-1"
    )]
    fn set(&mut self, code: RawKey, down: bool) {
        let bit = match code {
            RawKey::LeftShift => Self::LEFT_SHIFT,
            RawKey::RightShift => Self::RIGHT_SHIFT,
            RawKey::LeftControl => Self::LEFT_CTRL,
            RawKey::RightControl => Self::RIGHT_CTRL,
            RawKey::LeftAlt => Self::LEFT_ALT,
            RawKey::RightAlt => Self::RIGHT_ALT,
            _ => return,
        };
        if down {
            self.0 |= bit;
        } else {
            self.0 &= !bit;
        }
    }

    /// The held modifiers, either side counting.
    fn modifiers(self) -> Modifiers {
        Modifiers {
            shift: self.0 & Self::SHIFT != 0,
            ctrl: self.0 & Self::CTRL != 0,
            alt: self.0 & Self::ALT != 0,
        }
    }
}

/// Largest distance in physical pixels, per axis, between a pointer event
/// and the pen sample it is paired with.
const PEN_MATCH_PX: f32 = 0.01;

/// A pen sample from the window library: where a pen pointer event
/// happened and how hard the tip pressed (ADR-T35-1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PenSample {
    /// Position in physical pixels.
    pub pos: Vec2,
    /// Tip pressure in `[0, 1]`.
    pub pressure: f32,
}

/// Tilt and orientation angles of the most recent stylus sample (T230, ADR-T230-1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PenAxes {
    /// Stylus tilt angle from surface normal in radians (`0.0..=FRAC_PI_2`).
    pub tilt: f32,
    /// Stylus orientation angle in radians.
    pub orientation: f32,
}

/// How long a pen's left release is held back in case the tip bounces
/// straight down again (ADR-T42-1).
pub const PEN_BOUNCE_WINDOW: Duration = Duration::from_millis(60);

/// A pen release held back by the bounce window (ADR-T42-1).
#[derive(Debug, Clone, PartialEq)]
struct HeldRelease {
    /// The `PointerUp` to emit if the tip stays up.
    up: InputEvent,
    /// Frame time of the release.
    at: Instant,
    /// The last pointer move since the release.
    last_move: Option<InputEvent>,
}

/// Collects platform events as [`InputEvent`]s in arrival order.
///
/// Pointer events carry the modifiers whose keys are held (pointer events
/// have none of their own); key and character events carry the modifiers
/// the platform reports with them.
#[derive(Debug, Clone)]
pub struct Collector {
    events: Vec<InputEvent>,
    held: HeldMods,
    /// Last pointer position in logical pixels (for wheel events).
    pointer: Vec2,
    /// Physical pixels per logical pixel.
    dpi: f32,
    /// Wheel units the platform reports per notch.
    wheel_units_per_notch: f32,
    /// Pen samples of this frame not yet paired, oldest first.
    pen: VecDeque<PenSample>,
    /// Pressure of the last pointer event, as last emitted.
    pressure: Option<f32>,
    /// Tilt and orientation of the most recent Android stylus sample (T230, ADR-T230-1).
    pen_axes: Option<PenAxes>,
    /// Pen bounce window; zero holds nothing (ADR-T42-1).
    bounce_window: Duration,
    /// Frame time of the events being replayed.
    now: Instant,
    /// The pen release held back, if any.
    bounce: Option<HeldRelease>,
    /// Held keys and chars per press, for the anomaly detectors
    /// (ADR-T47-1).
    watch: KeyWatch,
    /// Flight recorder records of the events replayed so far.
    records: Vec<(Instant, Event)>,
    /// Pointer moves replayed since the last [`Collector::take_records`].
    moves: u32,
}

impl Default for Collector {
    fn default() -> Self {
        Self::new()
    }
}

impl Collector {
    /// An empty collector at DPI scale `1`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            events: Vec::new(),
            held: HeldMods::default(),
            pointer: Vec2::ZERO,
            dpi: 1.0,
            wheel_units_per_notch: 1.0,
            pen: VecDeque::new(),
            pressure: None,
            pen_axes: None,
            bounce_window: Duration::ZERO,
            now: Instant::now(),
            bounce: None,
            watch: KeyWatch::new(),
            records: Vec::new(),
            moves: 0,
        }
    }

    /// Moves the flight recorder records of the replayed events into
    /// `out`, ending with the frame's pointer move count (ADR-T47-1).
    pub fn take_records(&mut self, out: &mut Vec<(Instant, Event)>) {
        out.append(&mut self.records);
        if self.moves > 0 {
            let count = std::mem::take(&mut self.moves);
            out.push((self.now, Event::PointerMoves { count }));
        }
    }

    /// Keyboard focus moved: the held keys are forgotten (ADR-T47-1).
    pub fn focus_changed(&mut self) {
        self.watch.focus_changed();
    }

    /// Adds a flight recorder record at the frame time.
    fn record(&mut self, event: Event) {
        self.records.push((self.now, event));
    }

    /// Sets how many wheel units make one notch; ignored unless positive
    /// and finite.
    pub fn set_wheel_units_per_notch(&mut self, units: f32) {
        if units.is_finite() && units > 0.0 {
            self.wheel_units_per_notch = units;
        }
    }

    /// Replaces the queued pen samples with this frame's (ADR-T35-1).
    pub fn set_pen_samples(&mut self, samples: impl IntoIterator<Item = PenSample>) {
        self.pen.clear();
        self.pen.extend(samples);
    }

    /// Replays decoded Android stylus/eraser samples (including historical
    /// samples) through this collector and records the latest tilt and
    /// orientation metadata (T230, ADR-T230-1).
    pub fn replay_pen_samples(&mut self, samples: &[draw_sys::android::input::TouchSample]) {
        use draw_sys::android::input::{ToolType, emit_pen_raw_events};

        for sample in samples {
            if matches!(sample.tool, ToolType::Stylus | ToolType::Eraser)
                && sample.x.is_finite()
                && sample.y.is_finite()
            {
                let tilt = if sample.tilt.is_finite() {
                    sample.tilt.clamp(0.0, std::f32::consts::FRAC_PI_2)
                } else {
                    0.0
                };
                let orientation = if sample.orientation.is_finite() {
                    sample.orientation
                } else {
                    0.0
                };
                self.pen_axes = Some(PenAxes { tilt, orientation });
            }
        }
        let mut raw = Vec::with_capacity(samples.len().saturating_mul(2));
        emit_pen_raw_events(samples, &mut raw);
        for event in raw {
            self.handle(event);
        }
    }

    /// Returns the tilt and orientation of the most recently replayed stylus
    /// sample, if any (T230, ADR-T230-1).
    #[must_use]
    pub fn last_pen_axes(&self) -> Option<PenAxes> {
        self.pen_axes
    }

    /// Sets the pen bounce window (ADR-T42-1); zero turns it off.
    pub fn set_bounce_window(&mut self, window: Duration) {
        self.bounce_window = window;
    }

    /// Sets the frame time stamped on the following events.
    pub fn set_now(&mut self, now: Instant) {
        self.now = now;
    }

    /// Emits the held pen release, and the last move after it, once the
    /// bounce window has passed at the frame time. Returns whether a
    /// release is still held, so the caller can wake again for it.
    pub fn flush_bounce(&mut self) -> bool {
        if self
            .bounce
            .as_ref()
            .is_some_and(|held| !self.within_bounce(held))
        {
            self.release_bounce();
        }
        self.bounce.is_some()
    }

    /// Whether the frame time is still within the bounce window of `held`.
    fn within_bounce(&self, held: &HeldRelease) -> bool {
        self.now.saturating_duration_since(held.at) <= self.bounce_window
    }

    /// Emits the held pen release, if any, and the last move after it.
    fn release_bounce(&mut self) {
        if let Some(held) = self.bounce.take() {
            self.events.push(held.up);
            self.events.extend(held.last_move);
        }
    }

    /// Sets the DPI scale used for the following pointer events.
    pub fn set_dpi(&mut self, dpi: f32) {
        self.dpi = dpi;
    }

    /// Removes and yields the collected events, oldest first.
    pub fn drain(&mut self) -> impl Iterator<Item = InputEvent> + '_ {
        self.events.drain(..)
    }

    /// Pairs a pointer event at physical `(x, y)` with the oldest queued pen
    /// sample there, dropping older samples, and emits
    /// [`InputEvent::Pressure`] if the pressure changed (ADR-T35-1).
    /// Returns whether the event came from the pen.
    fn pair_pen(&mut self, x: f32, y: f32) -> bool {
        let near = |s: &PenSample| {
            (s.pos.x - x).abs() <= PEN_MATCH_PX && (s.pos.y - y).abs() <= PEN_MATCH_PX
        };
        let pressure = self.pen.iter().position(near).and_then(|i| {
            self.pen.drain(..i);
            self.pen.pop_front().map(|s| s.pressure)
        });
        if pressure.map(f32::to_bits) != self.pressure.map(f32::to_bits) {
            self.pressure = pressure;
            self.events.push(InputEvent::Pressure { pressure });
        }
        pressure.is_some()
    }

    /// Takes one platform event, in arrival order (ADR-T162-1).
    pub fn handle(&mut self, event: RawEvent) {
        match event {
            RawEvent::Key {
                key,
                mods,
                down: true,
                repeat,
            } => self.key_down(key, mods, repeat),
            RawEvent::Key {
                key,
                mods,
                down: false,
                ..
            } => self.key_up(key, mods),
            RawEvent::Char { ch, mods, repeat } => self.char(ch, mods, repeat),
            RawEvent::PointerMove { x, y } => self.pointer_move(x, y),
            RawEvent::Button {
                button,
                x,
                y,
                down: true,
            } => self.button_down(button, x, y),
            RawEvent::Button {
                button,
                x,
                y,
                down: false,
            } => self.button_up(button, x, y),
            RawEvent::Wheel { dy, .. } => self.wheel(dy),
            RawEvent::Tablet { x, y, pressure } => self.pen.push_back(PenSample {
                pos: Vec2::new(x, y),
                pressure,
            }),
            RawEvent::Backend(record) => {
                if matches!(
                    record.event,
                    BackendEvent::KeyboardEnter | BackendEvent::KeyboardLeave
                ) {
                    self.focus_changed();
                }
                self.records.push((record.at, from_backend(record.event)));
            }
            RawEvent::Resize(_) | RawEvent::Focus(_) | RawEvent::Seat(_) => {}
        }
    }

    fn pointer_move(&mut self, x: f32, y: f32) {
        self.moves = self.moves.saturating_add(1);
        self.pair_pen(x, y);
        let pos = self.track(x, y);
        let mods = self.held.modifiers();
        let event = InputEvent::PointerMove { pos, mods };
        match &mut self.bounce {
            Some(held) => held.last_move = Some(event),
            None => self.events.push(event),
        }
    }

    fn wheel(&mut self, y: f32) {
        self.record(Event::Wheel);
        self.release_bounce();
        if y != 0.0 {
            self.events.push(InputEvent::Scroll {
                pos: self.pointer,
                delta: y / self.wheel_units_per_notch,
            });
        }
    }

    fn button_down(&mut self, button: RawButton, x: f32, y: f32) {
        let pos = self.track(x, y);
        if let Some(button) = map_button(button) {
            self.record(Event::PointerDown(button));
            let pen = self.pair_pen(x, y);
            let mods = self.held.modifiers();
            let bounced = self.bounce.as_ref().is_some_and(|held| {
                pen && button == PointerButton::Left && self.within_bounce(held)
            });
            if bounced {
                // The tip bounced: the stroke goes on (ADR-T42-1).
                self.bounce = None;
                self.events.push(InputEvent::PointerMove { pos, mods });
                return;
            }
            self.release_bounce();
            self.events
                .push(InputEvent::PointerDown { pos, button, mods });
        }
    }

    fn button_up(&mut self, button: RawButton, x: f32, y: f32) {
        let pos = self.track(x, y);
        if let Some(button) = map_button(button) {
            self.record(Event::PointerUp(button));
            let pen = self.pair_pen(x, y);
            let mods = self.held.modifiers();
            let up = InputEvent::PointerUp { pos, button, mods };
            self.release_bounce();
            if pen && button == PointerButton::Left && !self.bounce_window.is_zero() {
                self.bounce = Some(HeldRelease {
                    up,
                    at: self.now,
                    last_move: None,
                });
            } else {
                self.events.push(up);
            }
        }
    }

    fn key_down(&mut self, code: RawKey, mods: RawMods, repeat: bool) {
        self.record(Event::KeyDown {
            key: key_tag(code, mods),
            repeat,
        });
        if let Some(anomaly) = self.watch.key_down(code, repeat) {
            self.record(Event::Anomaly(anomaly));
        }
        self.release_bounce();
        self.held.set(code, true);
        if let Some(key) = map_key(code) {
            let mods = map_mods(mods);
            // Holding the chord writes one file (ADR-T92-2, ADR-T114-2,
            // ADR-T115-1).
            let once = matches!(
                keymap::resolve(key, mods),
                Some(Command::ExportView | Command::ExportSvg | Command::CopyImage)
            );
            if !repeat || !once {
                self.events.push(InputEvent::KeyDown { key, mods });
            }
        }
    }

    fn char(&mut self, ch: char, mods: RawMods, repeat: bool) {
        self.record(Event::Char {
            class: char_class(ch),
            repeat,
        });
        if let Some(anomaly) = self.watch.char(repeat) {
            self.record(Event::Anomaly(anomaly));
        }
        self.release_bounce();
        let mods = map_mods(mods);
        self.events.push(InputEvent::Char { ch, mods });
    }

    fn key_up(&mut self, code: RawKey, mods: RawMods) {
        self.record(Event::KeyUp {
            key: key_tag(code, mods),
        });
        self.watch.key_up(code);
        self.release_bounce();
        self.held.set(code, false);
        if let Some(key) = map_key(code) {
            let mods = map_mods(mods);
            self.events.push(InputEvent::KeyUp { key, mods });
        }
    }

    /// Converts a physical position and remembers it as the pointer.
    fn track(&mut self, x: f32, y: f32) -> Vec2 {
        self.pointer = to_logical(x, y, self.dpi);
        self.pointer
    }
}

#[cfg(test)]
#[allow(non_upper_case_globals)]
pub(crate) mod test_keys {
    use super::Collector;
    use draw_sys::platform::{RawButton, RawEvent, RawKey, RawMods};

    pub(crate) struct KeyCode;

    impl KeyCode {
        pub(crate) const A: RawKey = RawKey::Letter('A');
        pub(crate) const B: RawKey = RawKey::Letter('B');
        pub(crate) const C: RawKey = RawKey::Letter('C');
        pub(crate) const D: RawKey = RawKey::Letter('D');
        pub(crate) const E: RawKey = RawKey::Letter('E');
        pub(crate) const F: RawKey = RawKey::Letter('F');
        pub(crate) const G: RawKey = RawKey::Letter('G');
        pub(crate) const H: RawKey = RawKey::Letter('H');
        pub(crate) const I: RawKey = RawKey::Letter('I');
        pub(crate) const J: RawKey = RawKey::Letter('J');
        pub(crate) const K: RawKey = RawKey::Letter('K');
        pub(crate) const L: RawKey = RawKey::Letter('L');
        pub(crate) const M: RawKey = RawKey::Letter('M');
        pub(crate) const N: RawKey = RawKey::Letter('N');
        pub(crate) const O: RawKey = RawKey::Letter('O');
        pub(crate) const P: RawKey = RawKey::Letter('P');
        pub(crate) const Q: RawKey = RawKey::Letter('Q');
        pub(crate) const R: RawKey = RawKey::Letter('R');
        pub(crate) const S: RawKey = RawKey::Letter('S');
        pub(crate) const T: RawKey = RawKey::Letter('T');
        pub(crate) const U: RawKey = RawKey::Letter('U');
        pub(crate) const V: RawKey = RawKey::Letter('V');
        pub(crate) const W: RawKey = RawKey::Letter('W');
        pub(crate) const X: RawKey = RawKey::Letter('X');
        pub(crate) const Y: RawKey = RawKey::Letter('Y');
        pub(crate) const Z: RawKey = RawKey::Letter('Z');
        pub(crate) const Key0: RawKey = RawKey::Digit(0);
        pub(crate) const Key1: RawKey = RawKey::Digit(1);
        pub(crate) const Key2: RawKey = RawKey::Digit(2);
        pub(crate) const Key3: RawKey = RawKey::Digit(3);
        pub(crate) const Key4: RawKey = RawKey::Digit(4);
        pub(crate) const Key5: RawKey = RawKey::Digit(5);
        pub(crate) const Key6: RawKey = RawKey::Digit(6);
        pub(crate) const Key7: RawKey = RawKey::Digit(7);
        pub(crate) const Key8: RawKey = RawKey::Digit(8);
        pub(crate) const Key9: RawKey = RawKey::Digit(9);
        pub(crate) const Escape: RawKey = RawKey::Escape;
        pub(crate) const Space: RawKey = RawKey::Space;
        pub(crate) const Tab: RawKey = RawKey::Tab;
        pub(crate) const Backspace: RawKey = RawKey::Backspace;
        pub(crate) const Delete: RawKey = RawKey::Delete;
        pub(crate) const Enter: RawKey = RawKey::Enter;
        pub(crate) const KpEnter: RawKey = RawKey::Enter;
        pub(crate) const Home: RawKey = RawKey::Home;
        pub(crate) const End: RawKey = RawKey::End;
        pub(crate) const Left: RawKey = RawKey::ArrowLeft;
        pub(crate) const Right: RawKey = RawKey::ArrowRight;
        pub(crate) const Up: RawKey = RawKey::ArrowUp;
        pub(crate) const Down: RawKey = RawKey::ArrowDown;
        pub(crate) const LeftBracket: RawKey = RawKey::BracketLeft;
        pub(crate) const RightBracket: RawKey = RawKey::BracketRight;
        pub(crate) const LeftShift: RawKey = RawKey::LeftShift;
        pub(crate) const LeftControl: RawKey = RawKey::LeftControl;
        pub(crate) const RightControl: RawKey = RawKey::RightControl;
        pub(crate) const LeftAlt: RawKey = RawKey::LeftAlt;
        pub(crate) const Comma: RawKey = RawKey::Other(0x002c);
        pub(crate) const Minus: RawKey = RawKey::Other(0x002d);
        pub(crate) const GraveAccent: RawKey = RawKey::Other(0x0060);
        pub(crate) const Kp1: RawKey = RawKey::Other(0xffb1);
        pub(crate) const Kp7: RawKey = RawKey::Other(0xffb7);
        pub(crate) const KpAdd: RawKey = RawKey::Other(0xffab);
        pub(crate) const F1: RawKey = RawKey::Other(0xffbe);
        pub(crate) const F5: RawKey = RawKey::Other(0xffc2);
        pub(crate) const F6: RawKey = RawKey::Other(0xffc3);
        pub(crate) const PrintScreen: RawKey = RawKey::Other(0xff61);
        pub(crate) const LeftSuper: RawKey = RawKey::Other(0xffeb);
        pub(crate) const Unknown: RawKey = RawKey::Other(0);
    }

    pub(crate) trait Drive {
        fn mouse_motion_event(&mut self, x: f32, y: f32);
        fn mouse_wheel_event(&mut self, dx: f32, dy: f32);
        fn mouse_button_down_event(&mut self, button: RawButton, x: f32, y: f32);
        fn mouse_button_up_event(&mut self, button: RawButton, x: f32, y: f32);
        fn char_event(&mut self, ch: char, mods: RawMods, repeat: bool);
        fn key_down_event(&mut self, key: RawKey, mods: RawMods, repeat: bool);
        fn key_up_event(&mut self, key: RawKey, mods: RawMods);
    }

    impl Drive for Collector {
        fn mouse_motion_event(&mut self, x: f32, y: f32) {
            self.handle(RawEvent::PointerMove { x, y });
        }
        fn mouse_wheel_event(&mut self, dx: f32, dy: f32) {
            self.handle(RawEvent::Wheel { dx, dy });
        }
        fn mouse_button_down_event(&mut self, button: RawButton, x: f32, y: f32) {
            self.handle(RawEvent::Button {
                button,
                x,
                y,
                down: true,
            });
        }
        fn mouse_button_up_event(&mut self, button: RawButton, x: f32, y: f32) {
            self.handle(RawEvent::Button {
                button,
                x,
                y,
                down: false,
            });
        }
        fn char_event(&mut self, ch: char, mods: RawMods, repeat: bool) {
            self.handle(RawEvent::Char { ch, mods, repeat });
        }
        fn key_down_event(&mut self, key: RawKey, mods: RawMods, repeat: bool) {
            self.handle(RawEvent::Key {
                key,
                mods,
                down: true,
                repeat,
            });
        }
        fn key_up_event(&mut self, key: RawKey, mods: RawMods) {
            self.handle(RawEvent::Key {
                key,
                mods,
                down: false,
                repeat: false,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_keys::{Drive, KeyCode};
    use super::*;
    use crate::core::geom::{Vec2, approx_eq};
    use crate::core::input::{InputEvent, Key, Modifiers, PointerButton};
    use draw_sys::platform::{RawButton as MouseButton, RawMods as KeyMods};

    const EPS: f32 = 1e-5;

    const NO_MODS: KeyMods = KeyMods {
        shift: false,
        ctrl: false,
        alt: false,
    };

    const CTRL: Modifiers = Modifiers {
        shift: false,
        ctrl: true,
        alt: false,
    };

    fn pos_eq(a: Vec2, b: Vec2) -> bool {
        a.approx_eq(b, EPS)
    }

    fn drain(collector: &mut Collector) -> Vec<InputEvent> {
        collector.drain().collect()
    }

    // AC-1

    #[test]
    fn map_key_letters_and_digits() {
        let letters = [
            (KeyCode::A, Key::A),
            (KeyCode::B, Key::B),
            (KeyCode::C, Key::C),
            (KeyCode::D, Key::D),
            (KeyCode::E, Key::E),
            (KeyCode::F, Key::F),
            (KeyCode::G, Key::G),
            (KeyCode::H, Key::H),
            (KeyCode::I, Key::I),
            (KeyCode::J, Key::J),
            (KeyCode::K, Key::K),
            (KeyCode::L, Key::L),
            (KeyCode::M, Key::M),
            (KeyCode::N, Key::N),
            (KeyCode::O, Key::O),
            (KeyCode::P, Key::P),
            (KeyCode::Q, Key::Q),
            (KeyCode::R, Key::R),
            (KeyCode::S, Key::S),
            (KeyCode::T, Key::T),
            (KeyCode::U, Key::U),
            (KeyCode::V, Key::V),
            (KeyCode::W, Key::W),
            (KeyCode::X, Key::X),
            (KeyCode::Y, Key::Y),
            (KeyCode::Z, Key::Z),
        ];
        let digits = [
            (KeyCode::Key0, Key::Digit0),
            (KeyCode::Key1, Key::Digit1),
            (KeyCode::Key2, Key::Digit2),
            (KeyCode::Key3, Key::Digit3),
            (KeyCode::Key4, Key::Digit4),
            (KeyCode::Key5, Key::Digit5),
            (KeyCode::Key6, Key::Digit6),
            (KeyCode::Key7, Key::Digit7),
            (KeyCode::Key8, Key::Digit8),
            (KeyCode::Key9, Key::Digit9),
        ];
        for (code, key) in letters.into_iter().chain(digits) {
            assert_eq!(map_key(code), Some(key), "{code:?}");
        }
    }

    #[test]
    fn map_key_named_keys() {
        for (code, key) in [
            (KeyCode::Delete, Key::Delete),
            (KeyCode::Backspace, Key::Backspace),
            (KeyCode::Escape, Key::Escape),
            (KeyCode::Space, Key::Space),
            (KeyCode::Tab, Key::Tab),
            (KeyCode::LeftBracket, Key::BracketLeft),
            (KeyCode::RightBracket, Key::BracketRight),
        ] {
            assert_eq!(map_key(code), Some(key), "{code:?}");
        }
    }

    #[test]
    fn arrows_map() {
        for (code, key) in [
            (KeyCode::Left, Key::ArrowLeft),
            (KeyCode::Right, Key::ArrowRight),
            (KeyCode::Up, Key::ArrowUp),
            (KeyCode::Down, Key::ArrowDown),
        ] {
            assert_eq!(map_key(code), Some(key), "{code:?}");
        }
    }

    #[test]
    fn map_key_editing_keys() {
        for (code, key) in [
            (KeyCode::Enter, Key::Enter),
            (KeyCode::KpEnter, Key::Enter),
            (KeyCode::Home, Key::Home),
            (KeyCode::End, Key::End),
        ] {
            assert_eq!(map_key(code), Some(key), "{code:?}");
        }
    }

    #[test]
    fn map_key_unbound_is_none() {
        for code in [
            KeyCode::LeftShift,
            KeyCode::RightControl,
            KeyCode::LeftAlt,
            KeyCode::LeftSuper,
            KeyCode::F1,
            KeyCode::Kp1,
            KeyCode::Minus,
            KeyCode::Unknown,
        ] {
            assert_eq!(map_key(code), None, "{code:?}");
        }
    }

    #[test]
    fn map_button_all() {
        assert_eq!(map_button(MouseButton::Left), Some(PointerButton::Left));
        assert_eq!(map_button(MouseButton::Middle), Some(PointerButton::Middle));
        assert_eq!(map_button(MouseButton::Right), Some(PointerButton::Right));
        assert_eq!(map_button(MouseButton::Other), None);
    }

    #[test]
    fn map_mods_keeps_shift_ctrl_and_alt() {
        // Arrange
        let mods = KeyMods {
            shift: true,
            ctrl: false,
            alt: true,
        };
        // Act
        let mapped = map_mods(mods);
        // Assert
        assert_eq!(
            mapped,
            Modifiers {
                shift: true,
                ctrl: false,
                alt: true,
            }
        );
    }

    #[test]
    fn to_logical_divides_by_dpi() {
        let p = to_logical(300.0, 150.0, 2.0);
        assert!(pos_eq(p, Vec2::new(150.0, 75.0)));
    }

    #[test]
    fn to_logical_bad_dpi_is_identity() {
        for dpi in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let p = to_logical(30.0, 40.0, dpi);
            assert!(pos_eq(p, Vec2::new(30.0, 40.0)), "dpi {dpi}");
        }
    }

    // AC-1b

    #[test]
    fn svg_export_chord_repeat_is_dropped() {
        // Arrange
        let mut c = Collector::new();
        let mods = KeyMods {
            ctrl: true,
            shift: true,
            ..NO_MODS
        };

        // Act: a press, then what holding the keys sends.
        c.key_down_event(KeyCode::E, mods, false);
        c.key_down_event(KeyCode::E, mods, true);
        let events = drain(&mut c);

        // Assert
        assert_eq!(events.len(), 1, "{events:?}");
    }

    #[test]
    fn export_chord_repeat_is_dropped() {
        // Arrange
        let mut c = Collector::new();
        let mods = KeyMods {
            ctrl: true,
            ..NO_MODS
        };

        // Act: a press, then what holding the keys sends.
        c.key_down_event(KeyCode::E, mods, false);
        c.key_down_event(KeyCode::E, mods, true);
        c.key_down_event(KeyCode::E, mods, true);
        let events = drain(&mut c);

        // Assert
        assert_eq!(
            events,
            [InputEvent::KeyDown {
                key: Key::E,
                mods: CTRL,
            }]
        );
    }

    #[test]
    fn copy_image_chord_repeat_is_dropped() {
        // Arrange
        let mut c = Collector::new();
        let mods = KeyMods {
            ctrl: true,
            shift: true,
            ..NO_MODS
        };

        // Act
        c.key_down_event(KeyCode::C, mods, false);
        c.key_down_event(KeyCode::C, mods, true);
        let events = drain(&mut c);

        // Assert
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn repeat_of_other_chords_is_kept() {
        // Arrange
        let mut c = Collector::new();
        let mods = KeyMods {
            ctrl: true,
            ..NO_MODS
        };

        // Act
        c.key_down_event(KeyCode::Z, mods, false);
        c.key_down_event(KeyCode::Z, mods, true);
        c.key_down_event(KeyCode::E, NO_MODS, true);
        let events = drain(&mut c);

        // Assert
        assert_eq!(events.len(), 3, "{events:?}");
    }

    #[test]
    fn collector_translates_in_order() {
        // Arrange
        let mut c = Collector::new();
        // Act
        c.key_down_event(KeyCode::P, NO_MODS, false);
        c.mouse_button_down_event(MouseButton::Left, 10.0, 20.0);
        c.mouse_motion_event(11.0, 21.0);
        c.mouse_motion_event(12.0, 22.0);
        c.mouse_button_up_event(MouseButton::Left, 12.0, 22.0);
        c.key_down_event(KeyCode::P, NO_MODS, true);
        c.key_up_event(KeyCode::P, NO_MODS);
        let events = drain(&mut c);
        // Assert
        let none = Modifiers::NONE;
        let expected = [
            InputEvent::KeyDown {
                key: Key::P,
                mods: none,
            },
            InputEvent::PointerDown {
                pos: Vec2::new(10.0, 20.0),
                button: PointerButton::Left,
                mods: none,
            },
            InputEvent::PointerMove {
                pos: Vec2::new(11.0, 21.0),
                mods: none,
            },
            InputEvent::PointerMove {
                pos: Vec2::new(12.0, 22.0),
                mods: none,
            },
            InputEvent::PointerUp {
                pos: Vec2::new(12.0, 22.0),
                button: PointerButton::Left,
                mods: none,
            },
            InputEvent::KeyDown {
                key: Key::P,
                mods: none,
            },
            InputEvent::KeyUp {
                key: Key::P,
                mods: none,
            },
        ];
        assert_eq!(events, expected);
        assert!(drain(&mut c).is_empty(), "drain empties the queue");
    }

    #[test]
    fn collector_scroll_uses_last_pointer() {
        // Arrange
        let mut c = Collector::new();
        // Act
        c.mouse_motion_event(40.0, 50.0);
        c.mouse_wheel_event(0.0, -1.0);
        c.mouse_wheel_event(3.0, 0.0);
        let events = drain(&mut c);
        // Assert
        assert_eq!(events.len(), 2, "{events:?}");
        let InputEvent::Scroll { pos, delta } = events[1] else {
            panic!("expected scroll, got {:?}", events[1]);
        };
        assert!(pos_eq(pos, Vec2::new(40.0, 50.0)));
        assert!(approx_eq(delta, -1.0, EPS));
    }

    #[test]
    fn collector_scroll_divides_by_units_per_notch() {
        // Arrange: a Wayland compositor reporting 15 units per notch
        let mut c = Collector::new();
        c.set_wheel_units_per_notch(15.0);
        // Act
        c.mouse_wheel_event(0.0, 15.0);
        c.mouse_wheel_event(0.0, -7.5);
        let events = drain(&mut c);
        // Assert
        let deltas: Vec<f32> = events
            .iter()
            .filter_map(|event| match event {
                InputEvent::Scroll { delta, .. } => Some(*delta),
                _ => None,
            })
            .collect();
        assert_eq!(deltas.len(), 2, "{events:?}");
        assert!(approx_eq(deltas[0], 1.0, EPS));
        assert!(approx_eq(deltas[1], -0.5, EPS));
    }

    #[test]
    fn collector_ignores_non_positive_units_per_notch() {
        // Arrange
        let mut c = Collector::new();
        c.set_wheel_units_per_notch(0.0);
        c.set_wheel_units_per_notch(f32::NAN);
        // Act
        c.mouse_wheel_event(0.0, 1.0);
        let events = drain(&mut c);
        // Assert: still one notch per unit
        let InputEvent::Scroll { delta, .. } = events[0] else {
            panic!("expected scroll, got {:?}", events[0]);
        };
        assert!(approx_eq(delta, 1.0, EPS));
    }

    #[test]
    fn collector_skips_unmapped() {
        // Arrange
        let mut c = Collector::new();
        // Act
        c.key_down_event(KeyCode::F5, NO_MODS, false);
        c.key_up_event(KeyCode::F6, NO_MODS);
        c.mouse_button_down_event(MouseButton::Other, 1.0, 1.0);
        c.mouse_button_up_event(MouseButton::Other, 1.0, 1.0);
        // Assert
        assert_eq!(drain(&mut c), []);
    }

    #[test]
    fn collector_char_event_becomes_char() {
        // Arrange
        let mut c = Collector::new();
        let ctrl = KeyMods {
            ctrl: true,
            ..NO_MODS
        };

        // Act: miniquad sends the character before its key.
        c.char_event('β', NO_MODS, false);
        c.key_down_event(KeyCode::B, NO_MODS, false);
        c.char_event('z', ctrl, true);
        let events = drain(&mut c);

        // Assert
        assert_eq!(
            events,
            [
                InputEvent::Char {
                    ch: 'β',
                    mods: Modifiers::NONE,
                },
                InputEvent::KeyDown {
                    key: Key::B,
                    mods: Modifiers::NONE,
                },
                InputEvent::Char {
                    ch: 'z',
                    mods: CTRL
                },
            ]
        );
    }

    #[test]
    fn collector_pointer_mods_follow_modifier_keys() {
        // Arrange
        let mut c = Collector::new();
        let ctrl_mods = KeyMods {
            ctrl: true,
            ..NO_MODS
        };
        // Act
        c.key_down_event(KeyCode::LeftControl, NO_MODS, false);
        c.key_down_event(KeyCode::RightControl, ctrl_mods, false);
        c.mouse_button_down_event(MouseButton::Left, 1.0, 1.0);
        c.key_up_event(KeyCode::LeftControl, ctrl_mods);
        c.mouse_motion_event(2.0, 2.0);
        c.key_up_event(KeyCode::RightControl, ctrl_mods);
        c.mouse_motion_event(3.0, 3.0);
        c.key_down_event(KeyCode::LeftShift, NO_MODS, false);
        c.mouse_button_up_event(MouseButton::Left, 3.0, 3.0);
        let events = drain(&mut c);
        // Assert
        let shift = Modifiers {
            shift: true,
            ..Modifiers::NONE
        };
        let mods: Vec<Modifiers> = events
            .iter()
            .filter_map(|e| match *e {
                InputEvent::PointerDown { mods, .. }
                | InputEvent::PointerMove { mods, .. }
                | InputEvent::PointerUp { mods, .. } => Some(mods),
                _ => None,
            })
            .collect();
        assert_eq!(mods, [CTRL, CTRL, Modifiers::NONE, shift]);
    }

    #[test]
    fn collector_scales_by_dpi() {
        // Arrange
        let mut c = Collector::new();
        c.set_dpi(2.0);
        // Act
        c.mouse_button_down_event(MouseButton::Right, 100.0, 60.0);
        c.mouse_wheel_event(0.0, 1.0);
        let events = drain(&mut c);
        // Assert
        let expected = Vec2::new(50.0, 30.0);
        match events[..] {
            [
                InputEvent::PointerDown { pos: down, .. },
                InputEvent::Scroll { pos: wheel, .. },
            ] => {
                assert!(pos_eq(down, expected));
                assert!(pos_eq(wheel, expected));
            }
            _ => panic!("unexpected events {events:?}"),
        }
    }

    #[test]
    fn collector_key_events_carry_event_mods() {
        // Arrange
        let mut c = Collector::new();
        let mods = KeyMods {
            ctrl: true,
            shift: true,
            ..NO_MODS
        };
        // Act
        c.key_down_event(KeyCode::Z, mods, false);
        let events = drain(&mut c);
        // Assert
        assert_eq!(
            events,
            [InputEvent::KeyDown {
                key: Key::Z,
                mods: Modifiers {
                    shift: true,
                    ctrl: true,
                    alt: false,
                },
            }]
        );
    }

    // ---- T35 pen samples ---------------------------------------------------

    fn sample(x: f32, y: f32, pressure: f32) -> PenSample {
        PenSample {
            pos: Vec2::new(x, y),
            pressure,
        }
    }

    fn pressure(p: Option<f32>) -> InputEvent {
        InputEvent::Pressure { pressure: p }
    }

    fn moved(x: f32, y: f32) -> InputEvent {
        InputEvent::PointerMove {
            pos: Vec2::new(x, y),
            mods: Modifiers::NONE,
        }
    }

    #[test]
    fn collector_pairs_pen_samples_with_pointer_events() {
        // Arrange: physical pixels at DPI 2.
        let mut c = Collector::new();
        c.set_dpi(2.0);
        c.set_pen_samples(vec![sample(20.0, 20.0, 0.3), sample(40.0, 20.0, 0.6)]);

        // Act
        c.mouse_motion_event(20.0, 20.0);
        c.mouse_button_down_event(MouseButton::Left, 40.0, 20.0);
        let events = drain(&mut c);

        // Assert
        assert_eq!(
            events,
            [
                pressure(Some(0.3)),
                moved(10.0, 10.0),
                pressure(Some(0.6)),
                InputEvent::PointerDown {
                    pos: Vec2::new(20.0, 10.0),
                    button: PointerButton::Left,
                    mods: Modifiers::NONE,
                },
            ]
        );
    }

    #[test]
    fn collector_emits_pressure_only_when_it_changes() {
        // Arrange
        let mut c = Collector::new();
        c.set_pen_samples(vec![sample(1.0, 1.0, 0.5), sample(2.0, 1.0, 0.5)]);

        // Act
        c.mouse_motion_event(1.0, 1.0);
        c.mouse_motion_event(2.0, 1.0);
        let events = drain(&mut c);

        // Assert
        assert_eq!(
            events,
            [pressure(Some(0.5)), moved(1.0, 1.0), moved(2.0, 1.0)]
        );
    }

    #[test]
    fn collector_mouse_after_pen_clears_pressure() {
        // Arrange
        let mut c = Collector::new();
        c.set_pen_samples(vec![sample(1.0, 1.0, 0.5)]);

        // Act
        c.mouse_motion_event(1.0, 1.0);
        c.mouse_motion_event(50.0, 50.0);
        c.mouse_motion_event(60.0, 50.0);
        let events = drain(&mut c);

        // Assert
        assert_eq!(
            events,
            [
                pressure(Some(0.5)),
                moved(1.0, 1.0),
                pressure(None),
                moved(50.0, 50.0),
                moved(60.0, 50.0),
            ]
        );
    }

    #[test]
    fn collector_drops_samples_older_than_the_match() {
        // Arrange
        let mut c = Collector::new();
        c.set_pen_samples(vec![
            sample(1.0, 1.0, 0.2),
            sample(2.0, 2.0, 0.4),
            sample(3.0, 3.0, 0.6),
        ]);

        // Act: the event at (1, 1) comes after the (2, 2) match.
        c.mouse_motion_event(2.0, 2.0);
        c.mouse_motion_event(1.0, 1.0);
        c.mouse_motion_event(3.0, 3.0);
        let events = drain(&mut c);

        // Assert
        assert_eq!(
            events,
            [
                pressure(Some(0.4)),
                moved(2.0, 2.0),
                pressure(None),
                moved(1.0, 1.0),
                pressure(Some(0.6)),
                moved(3.0, 3.0),
            ]
        );
    }

    // ---- T40 copied wl_pointer input on Wayland ---------------------------

    use draw_sys::platform::pointer_shadowed_by_pen;

    /// A `wl_pointer.motion` the compositor copied from the pen, as the
    /// Wayland backend forwards it given each tool's proximity.
    fn copied_pointer_motion(c: &mut Collector, in_proximity: &[bool], x: f32, y: f32) {
        if !pointer_shadowed_by_pen(in_proximity.iter().copied()) {
            c.mouse_motion_event(x, y);
        }
    }

    #[test]
    fn pointer_shadowed_by_pen_with_a_tool_in_proximity_is_true() {
        // Arrange: a pen in proximity, its eraser end not.
        let tools = [false, true];

        // Act
        let dropped = pointer_shadowed_by_pen(tools);

        // Assert
        assert!(dropped);
    }

    #[test]
    fn pointer_shadowed_by_pen_without_tools_in_proximity_is_false() {
        // Arrange
        let none: [bool; 0] = [];
        let away = [false, false];

        // Act
        let dropped_none = pointer_shadowed_by_pen(none);
        let dropped_away = pointer_shadowed_by_pen(away);

        // Assert
        assert!(!dropped_none);
        assert!(!dropped_away);
    }

    #[test]
    fn collector_replayed_wayland_down_with_pen_in_proximity_gets_pressure() {
        // Arrange: Hyprland's tip-down from the T40 log. The tool frame
        // pushed two samples (motion, down) at the copied motion's spot.
        let (x, y) = (226.605_47, 121.929_69);
        let p = 10_539.0 / 65_535.0;
        let mut c = Collector::new();
        c.set_pen_samples(vec![sample(x, y, p), sample(x, y, p)]);

        // Act: wl_pointer copy, tool motion, tool down.
        copied_pointer_motion(&mut c, &[true], x, y);
        c.mouse_motion_event(x, y);
        c.mouse_button_down_event(MouseButton::Left, x, y);
        let events = drain(&mut c);

        // Assert
        assert_eq!(
            events,
            [
                pressure(Some(p)),
                moved(x, y),
                InputEvent::PointerDown {
                    pos: Vec2::new(x, y),
                    button: PointerButton::Left,
                    mods: Modifiers::NONE,
                },
            ]
        );
    }

    #[test]
    fn collector_replayed_wayland_motion_after_proximity_out_has_no_pressure() {
        // Arrange: the pen has left; the mouse moves.
        let mut c = Collector::new();
        c.set_pen_samples(vec![sample(1.0, 1.0, 0.5)]);
        c.mouse_motion_event(1.0, 1.0);

        // Act
        copied_pointer_motion(&mut c, &[false], 30.0, 40.0);
        let events = drain(&mut c);

        // Assert
        assert_eq!(
            events,
            [
                pressure(Some(0.5)),
                moved(1.0, 1.0),
                pressure(None),
                moved(30.0, 40.0),
            ]
        );
    }

    // ---- T42 pen tip bounces -----------------------------------------------

    use std::time::{Duration, Instant};

    const MS: Duration = Duration::from_millis(1);

    /// A collector in pen mode at frame time `t0`.
    fn bouncing(t0: Instant) -> Collector {
        let mut c = Collector::new();
        c.set_bounce_window(PEN_BOUNCE_WINDOW);
        c.set_now(t0);
        c
    }

    /// The pen moves to `(x, y)`.
    fn pen_move(c: &mut Collector, x: f32, y: f32) {
        c.set_pen_samples(vec![sample(x, y, 0.5)]);
        c.mouse_motion_event(x, y);
    }

    /// The pen tip goes down (`down`) or up at `(x, y)`.
    fn pen_tip(c: &mut Collector, down: bool, x: f32, y: f32) {
        c.set_pen_samples(vec![sample(x, y, 0.5)]);
        if down {
            c.mouse_button_down_event(MouseButton::Left, x, y);
        } else {
            c.mouse_button_up_event(MouseButton::Left, x, y);
        }
    }

    /// The events without pressure updates.
    fn actions(c: &mut Collector) -> Vec<InputEvent> {
        drain(c)
            .into_iter()
            .filter(|e| !matches!(e, InputEvent::Pressure { .. }))
            .collect()
    }

    fn button(down: bool, button: PointerButton, x: f32, y: f32) -> InputEvent {
        let pos = Vec2::new(x, y);
        let mods = Modifiers::NONE;
        if down {
            InputEvent::PointerDown { pos, button, mods }
        } else {
            InputEvent::PointerUp { pos, button, mods }
        }
    }

    #[test]
    fn collector_pen_bounce_within_window_joins_the_stroke() {
        // Arrange: a stroke in progress.
        let t0 = Instant::now();
        let mut c = bouncing(t0);
        pen_tip(&mut c, true, 10.0, 10.0);
        pen_move(&mut c, 20.0, 10.0);
        drain(&mut c);

        // Act: the tip bounces 20 ms later, 40 px further along.
        pen_tip(&mut c, false, 20.0, 10.0);
        pen_move(&mut c, 40.0, 10.0);
        c.set_now(t0 + 20 * MS);
        pen_tip(&mut c, true, 60.0, 10.0);
        let still_held = c.flush_bounce();
        pen_move(&mut c, 70.0, 10.0);

        // Assert
        assert!(!still_held);
        assert_eq!(actions(&mut c), [moved(60.0, 10.0), moved(70.0, 10.0)]);
    }

    #[test]
    fn collector_pen_release_is_held_inside_the_window() {
        // Arrange
        let t0 = Instant::now();
        let mut c = bouncing(t0);
        pen_tip(&mut c, true, 10.0, 10.0);
        drain(&mut c);

        // Act
        pen_tip(&mut c, false, 10.0, 10.0);
        pen_move(&mut c, 15.0, 10.0);
        c.set_now(t0 + PEN_BOUNCE_WINDOW.saturating_sub(MS));
        let still_held = c.flush_bounce();

        // Assert
        assert!(still_held);
        assert_eq!(actions(&mut c), []);
    }

    #[test]
    fn collector_pen_release_after_the_window_is_handed_on() {
        // Arrange
        let t0 = Instant::now();
        let mut c = bouncing(t0);
        pen_tip(&mut c, true, 10.0, 10.0);
        drain(&mut c);
        pen_tip(&mut c, false, 10.0, 10.0);
        pen_move(&mut c, 15.0, 10.0);
        pen_move(&mut c, 18.0, 10.0);

        // Act
        c.set_now(t0 + PEN_BOUNCE_WINDOW + MS);
        let still_held = c.flush_bounce();
        pen_move(&mut c, 30.0, 10.0);

        // Assert: the release, the last held move, then moves as usual.
        assert!(!still_held);
        assert_eq!(
            actions(&mut c),
            [
                button(false, PointerButton::Left, 10.0, 10.0),
                moved(18.0, 10.0),
                moved(30.0, 10.0),
            ]
        );
    }

    #[test]
    fn collector_pen_press_after_the_window_starts_a_new_stroke() {
        // Arrange
        let t0 = Instant::now();
        let mut c = bouncing(t0);
        pen_tip(&mut c, true, 10.0, 10.0);
        drain(&mut c);
        pen_tip(&mut c, false, 10.0, 10.0);

        // Act: the next press comes 300 ms later, before any flush.
        c.set_now(t0 + 300 * MS);
        pen_tip(&mut c, true, 50.0, 50.0);

        // Assert
        assert_eq!(
            actions(&mut c),
            [
                button(false, PointerButton::Left, 10.0, 10.0),
                button(true, PointerButton::Left, 50.0, 50.0),
            ]
        );
    }

    #[test]
    fn collector_key_flushes_the_held_release_first() {
        // Arrange
        let t0 = Instant::now();
        let mut c = bouncing(t0);
        pen_tip(&mut c, true, 10.0, 10.0);
        drain(&mut c);
        pen_tip(&mut c, false, 10.0, 10.0);
        pen_move(&mut c, 12.0, 10.0);

        // Act
        c.key_down_event(KeyCode::Z, NO_MODS, false);
        c.char_event('z', NO_MODS, false);
        c.mouse_wheel_event(0.0, 1.0);

        // Assert
        let events = actions(&mut c);
        assert_eq!(
            events[..3],
            [
                button(false, PointerButton::Left, 10.0, 10.0),
                moved(12.0, 10.0),
                InputEvent::KeyDown {
                    key: Key::Z,
                    mods: Modifiers::NONE,
                },
            ]
        );
        assert_eq!(events.len(), 5, "{events:?}");
        assert!(!c.flush_bounce());
    }

    #[test]
    fn collector_other_button_flushes_the_held_release_first() {
        // Arrange
        let t0 = Instant::now();
        let mut c = bouncing(t0);
        pen_tip(&mut c, true, 10.0, 10.0);
        drain(&mut c);
        pen_tip(&mut c, false, 10.0, 10.0);

        // Act: a barrel button, 5 ms later.
        c.set_now(t0 + 5 * MS);
        c.set_pen_samples(vec![sample(10.0, 10.0, 0.0)]);
        c.mouse_button_down_event(MouseButton::Middle, 10.0, 10.0);

        // Assert
        assert_eq!(
            actions(&mut c),
            [
                button(false, PointerButton::Left, 10.0, 10.0),
                button(true, PointerButton::Middle, 10.0, 10.0),
            ]
        );
    }

    #[test]
    fn collector_mouse_release_is_never_held() {
        // Arrange: no pen samples, so these are mouse events.
        let mut c = bouncing(Instant::now());
        c.mouse_button_down_event(MouseButton::Left, 10.0, 10.0);
        drain(&mut c);

        // Act
        c.mouse_button_up_event(MouseButton::Left, 10.0, 10.0);
        let still_held = c.flush_bounce();

        // Assert
        assert!(!still_held);
        assert_eq!(
            actions(&mut c),
            [button(false, PointerButton::Left, 10.0, 10.0)]
        );
    }

    #[test]
    fn collector_without_a_window_passes_pen_releases() {
        // Arrange: no `set_bounce_window`.
        let mut c = Collector::new();
        c.set_now(Instant::now());
        pen_tip(&mut c, true, 10.0, 10.0);
        drain(&mut c);

        // Act
        pen_tip(&mut c, false, 10.0, 10.0);
        pen_tip(&mut c, true, 20.0, 10.0);

        // Assert
        assert_eq!(
            actions(&mut c),
            [
                button(false, PointerButton::Left, 10.0, 10.0),
                button(true, PointerButton::Left, 20.0, 10.0),
            ]
        );
    }

    // ---- T44 one device per Wayland seat capability ----------------------

    use draw_sys::platform::{DeviceChange, device_change, has_release_request};

    /// Replays `capabilities` events for one device, each saying whether
    /// the capability is announced, as the Wayland backend applies them.
    /// Returns the changes made and whether a device exists at the end.
    fn replay_capabilities(announced: &[bool]) -> (Vec<DeviceChange>, bool) {
        let mut exists = false;
        let mut changes = Vec::new();
        for &announced in announced {
            let change = device_change(exists, announced);
            match change {
                DeviceChange::Create => exists = true,
                DeviceChange::Release => exists = false,
                DeviceChange::Keep => {}
            }
            changes.push(change);
        }
        (changes, exists)
    }

    #[test]
    fn seat_device_change_announced_without_device_creates() {
        // Act
        let change = device_change(false, true);

        // Assert
        assert_eq!(change, DeviceChange::Create);
    }

    #[test]
    fn seat_device_change_announced_with_device_keeps() {
        // Act
        let change = device_change(true, true);

        // Assert
        assert_eq!(change, DeviceChange::Keep);
    }

    #[test]
    fn seat_device_change_withdrawn_with_device_releases() {
        // Act
        let change = device_change(true, false);

        // Assert
        assert_eq!(change, DeviceChange::Release);
    }

    #[test]
    fn seat_device_change_withdrawn_without_device_keeps() {
        // Act
        let change = device_change(false, false);

        // Assert
        assert_eq!(change, DeviceChange::Keep);
    }

    #[test]
    fn seat_capabilities_sent_three_times_create_one_device() {
        // Arrange: the compositor announces the keyboard, then re-sends
        // the same capabilities twice.
        let announced = [true, true, true];

        // Act
        let (changes, exists) = replay_capabilities(&announced);

        // Assert
        let created = changes
            .iter()
            .filter(|&&c| c == DeviceChange::Create)
            .count();
        assert_eq!(created, 1);
        assert!(exists);
    }

    #[test]
    fn seat_capability_regained_creates_a_new_device() {
        // Arrange: the keyboard is unplugged and plugged back in.
        let announced = [true, false, true];

        // Act
        let (changes, exists) = replay_capabilities(&announced);

        // Assert
        assert_eq!(
            changes,
            [
                DeviceChange::Create,
                DeviceChange::Release,
                DeviceChange::Create
            ]
        );
        assert!(exists);
    }

    #[test]
    fn seat_release_request_from_version_3() {
        // Act + Assert
        assert!(!has_release_request(1));
        assert!(!has_release_request(2));
        assert!(has_release_request(3));
        assert!(has_release_request(4));
    }

    // ---- T83 paste text ----------------------------------------------------

    #[test]
    fn wants_clipboard_only_for_ctrl_v_while_editing() {
        // Arrange
        let down = |key, mods| InputEvent::KeyDown { key, mods };
        let ctrl_v = down(Key::V, CTRL);
        let ctrl_shift = Modifiers {
            shift: true,
            ..CTRL
        };

        // Act / Assert
        assert!(wants_clipboard(&ctrl_v, true));
        assert!(!wants_clipboard(&ctrl_v, false), "shapes paste as before");
        assert!(!wants_clipboard(&down(Key::V, Modifiers::NONE), true));
        assert!(!wants_clipboard(&down(Key::V, ctrl_shift), true));
        assert!(!wants_clipboard(&down(Key::C, CTRL), true));
        assert!(!wants_clipboard(
            &InputEvent::KeyUp {
                key: Key::V,
                mods: CTRL,
            },
            true
        ));
        assert!(!wants_clipboard(
            &InputEvent::Char {
                ch: 'v',
                mods: CTRL,
            },
            true
        ));
    }

    #[test]
    fn paste_event_needs_some_text() {
        assert_eq!(paste_event(None), None);
        assert_eq!(paste_event(Some(String::new())), None);
        assert_eq!(
            paste_event(Some("a".to_owned())),
            Some(InputEvent::Paste("a".to_owned()))
        );
    }

    // ---- T84 grid from text ------------------------------------------------

    #[test]
    fn wants_grid_clipboard_only_for_ctrl_shift_v_outside_edit() {
        // Arrange
        let down = |key, mods| InputEvent::KeyDown { key, mods };
        let ctrl_shift = Modifiers {
            shift: true,
            ..CTRL
        };
        let chord = down(Key::V, ctrl_shift);

        // Act / Assert
        assert!(wants_grid_clipboard(&chord, false));
        assert!(!wants_grid_clipboard(&chord, true), "no grid while editing");
        assert!(!wants_grid_clipboard(&down(Key::V, CTRL), false));
        assert!(!wants_grid_clipboard(&down(Key::C, ctrl_shift), false));
        assert!(!wants_grid_clipboard(
            &InputEvent::KeyUp {
                key: Key::V,
                mods: ctrl_shift,
            },
            false
        ));
    }

    #[test]
    fn paste_grid_event_needs_some_text() {
        assert_eq!(paste_grid_event(None), None);
        assert_eq!(paste_grid_event(Some(String::new())), None);
        assert_eq!(
            paste_grid_event(Some("a".to_owned())),
            Some(InputEvent::PasteGrid("a".to_owned()))
        );
    }

    // T47: flight recorder records (ADR-T47-1).

    fn records(collector: &mut Collector) -> Vec<crate::shell::diag::event::Event> {
        let mut out = Vec::new();
        collector.take_records(&mut out);
        out.into_iter().map(|(_, event)| event).collect()
    }

    #[test]
    fn collector_records_held_key_pressed_again() {
        // Arrange
        use crate::shell::diag::event::{Anomaly, Event};
        let mut collector = Collector::new();

        // Act
        collector.key_down_event(KeyCode::A, NO_MODS, false);
        collector.key_down_event(KeyCode::A, NO_MODS, false);

        // Assert
        let recorded = records(&mut collector);
        assert!(
            recorded.contains(&Event::Anomaly(Anomaly::HeldKeyPressedAgain)),
            "{recorded:?}"
        );
        assert!(records(&mut collector).is_empty(), "taken once");
    }

    #[test]
    fn collector_records_text_keys_without_identity() {
        // Arrange
        use crate::shell::diag::event::{CharClass, Event, KeyTag};
        let mut collector = Collector::new();

        // Act
        collector.key_down_event(KeyCode::S, NO_MODS, false);
        collector.char_event('s', NO_MODS, false);
        collector.key_up_event(KeyCode::S, NO_MODS);
        collector.key_down_event(KeyCode::Escape, NO_MODS, false);
        for x in 0..3 {
            collector.mouse_motion_event(x as f32, 0.0);
        }

        // Assert
        assert_eq!(
            records(&mut collector),
            vec![
                Event::KeyDown {
                    key: KeyTag::Text,
                    repeat: false
                },
                Event::Char {
                    class: CharClass::Letter,
                    repeat: false
                },
                Event::KeyUp { key: KeyTag::Text },
                Event::KeyDown {
                    key: KeyTag::Named(KeyCode::Escape),
                    repeat: false
                },
                Event::PointerMoves { count: 3 },
            ]
        );
    }

    #[test]
    fn collector_focus_change_forgets_held_keys() {
        // Arrange
        use crate::shell::diag::event::Event;
        let mut collector = Collector::new();
        collector.key_down_event(KeyCode::A, NO_MODS, false);

        // Act
        collector.focus_changed();
        collector.key_down_event(KeyCode::A, NO_MODS, false);

        // Assert
        let recorded = records(&mut collector);
        assert!(
            !recorded.iter().any(|e| matches!(e, Event::Anomaly(_))),
            "{recorded:?}"
        );
    }

    // ---- T162 the collector takes RawEvent -------------------------------

    use draw_sys::platform::{BackendEvent, BackendRecord, RawEvent};

    #[test]
    fn collector_tablet_event_pairs_pressure_with_pointer_event() {
        // Arrange
        let mut c = Collector::new();

        // Act: the pen sample, then the pointer move at the same spot.
        c.handle(RawEvent::Tablet {
            x: 5.0,
            y: 6.0,
            pressure: 0.5,
        });
        c.handle(RawEvent::PointerMove { x: 5.0, y: 6.0 });
        let events = drain(&mut c);

        // Assert
        assert_eq!(
            events,
            [
                InputEvent::Pressure {
                    pressure: Some(0.5)
                },
                InputEvent::PointerMove {
                    pos: Vec2::new(5.0, 6.0),
                    mods: Modifiers::NONE,
                },
            ]
        );
    }

    #[test]
    fn collector_backend_event_is_recorded_at_its_time() {
        // Arrange
        use crate::shell::diag::event::Event;
        let mut c = Collector::new();
        let at = Instant::now();

        // Act
        c.handle(RawEvent::Backend(BackendRecord {
            at,
            event: BackendEvent::ProximityIn,
        }));
        let mut out = Vec::new();
        c.take_records(&mut out);

        // Assert
        assert_eq!(out, [(at, Event::ProximityIn)]);
        assert_eq!(drain(&mut c), []);
    }

    #[test]
    fn collector_backend_focus_event_forgets_held_keys() {
        // Arrange
        use crate::shell::diag::event::Event;
        let mut c = Collector::new();
        c.key_down_event(KeyCode::A, NO_MODS, false);

        // Act
        c.handle(RawEvent::Backend(BackendRecord {
            at: Instant::now(),
            event: BackendEvent::KeyboardLeave,
        }));
        c.key_down_event(KeyCode::A, NO_MODS, false);

        // Assert
        let recorded = records(&mut c);
        assert!(
            !recorded.iter().any(|e| matches!(e, Event::Anomaly(_))),
            "{recorded:?}"
        );
    }

    #[test]
    fn collector_replays_historical_pen_samples_and_tracks_tilt_axes() {
        // Arrange
        use draw_sys::android::input::{ToolType, TouchPhase, TouchSample};

        let mut c = Collector::new();
        c.set_dpi(2.0);
        let mk = |phase, x, y, pressure, tilt, orientation, historical, time_ms| TouchSample {
            pointer_id: 1,
            tool: ToolType::Stylus,
            phase,
            x,
            y,
            pressure,
            size: 0.0,
            touch_major: 0.0,
            touch_minor: 0.0,
            tilt,
            orientation,
            stylus_primary: false,
            canceled: false,
            historical,
            time_ms,
        };
        let samples = [
            mk(TouchPhase::Down, 20.0, 40.0, 0.3, 0.2, -0.5, false, 10),
            mk(TouchPhase::Move, 40.0, 60.0, 0.6, 0.4, 0.1, true, 18),
            mk(TouchPhase::Move, 60.0, 80.0, 0.9, 0.5, 0.25, false, 26),
        ];

        // Act
        c.replay_pen_samples(&samples);
        let events = drain(&mut c);
        let axes = c.last_pen_axes();

        // Assert
        assert_eq!(
            events,
            [
                InputEvent::Pressure {
                    pressure: Some(0.3),
                },
                InputEvent::PointerDown {
                    pos: Vec2::new(10.0, 20.0),
                    button: PointerButton::Left,
                    mods: Modifiers::NONE,
                },
                InputEvent::Pressure {
                    pressure: Some(0.6),
                },
                InputEvent::PointerMove {
                    pos: Vec2::new(20.0, 30.0),
                    mods: Modifiers::NONE,
                },
                InputEvent::Pressure {
                    pressure: Some(0.9),
                },
                InputEvent::PointerMove {
                    pos: Vec2::new(30.0, 40.0),
                    mods: Modifiers::NONE,
                },
            ]
        );
        let Some(PenAxes { tilt, orientation }) = axes else {
            panic!("expected PenAxes to be recorded");
        };
        assert!(approx_eq(tilt, 0.5, EPS));
        assert!(approx_eq(orientation, 0.25, EPS));
    }
}
