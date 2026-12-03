//! Pure decoders of the Win32 window messages the window thread handles
//! (T188). No Windows types: the numbers are the documented ones, so the
//! tests run on every OS.

use crate::platform::{RawButton, RawEvent, RawKey, RawMods, WindowMetrics};

/// The DPI at which one logical pixel is one physical pixel.
pub const BASE_DPI: u32 = 96;
/// The window's width at start, in logical pixels.
pub const LOGICAL_WIDTH: u32 = 1280;
/// The window's height at start, in logical pixels.
pub const LOGICAL_HEIGHT: u32 = 800;

/// `WM_SIZE`.
pub const WM_SIZE: u32 = 0x0005;
/// `WM_CLOSE`.
pub const WM_CLOSE: u32 = 0x0010;
/// `WM_QUERYENDSESSION`.
pub const WM_QUERYENDSESSION: u32 = 0x0011;
/// `WM_ENDSESSION`.
pub const WM_ENDSESSION: u32 = 0x0016;
/// `WM_DPICHANGED`.
pub const WM_DPICHANGED: u32 = 0x02E0;
/// `SIZE_RESTORED`, the `wParam` of a plain `WM_SIZE`.
pub const SIZE_RESTORED: usize = 0;
/// `SIZE_MINIMIZED`, the `wParam` of `WM_SIZE` when the window is
/// minimized.
pub const SIZE_MINIMIZED: usize = 1;

/// A window message the window thread acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowMessage {
    /// `WM_SIZE`: the client area is `width × height` physical pixels.
    Resize {
        /// Client width in physical pixels.
        width: u32,
        /// Client height in physical pixels.
        height: u32,
    },
    /// `WM_SIZE` with `SIZE_MINIMIZED`.
    Minimized,
    /// `WM_DPICHANGED`: the window's monitor now has `dpi`.
    DpiChanged {
        /// The new DPI.
        dpi: u32,
    },
    /// `WM_CLOSE`: the user or the system asks to close the window.
    Close,
    /// `WM_QUERYENDSESSION`: may the session end?
    QueryEndSession,
    /// `WM_ENDSESSION`: the session ends (`ending`) or the end was
    /// cancelled.
    EndSession {
        /// Whether the session really ends.
        ending: bool,
    },
    /// Any other message: `DefWindowProc` handles it.
    Other,
}

/// The rectangle `WM_DPICHANGED` suggests, as position and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SuggestedRect {
    /// Left edge in physical screen pixels.
    pub x: i32,
    /// Top edge in physical screen pixels.
    pub y: i32,
    /// Width in physical pixels, 0 for inverted edges.
    pub width: u32,
    /// Height in physical pixels, 0 for inverted edges.
    pub height: u32,
}

/// The client size `WM_SIZE` packs in `lParam`: width in the low word,
/// height in the high word.
#[must_use]
pub fn size_from_lparam(lparam: isize) -> (u32, u32) {
    let bits = lparam as usize;
    ((bits & 0xFFFF) as u32, ((bits >> 16) & 0xFFFF) as u32)
}

/// The DPI `WM_DPICHANGED` packs in `wParam` (the low word; the high word
/// holds the same value).
#[must_use]
pub fn dpi_from_wparam(wparam: usize) -> u32 {
    (wparam & 0xFFFF) as u32
}

/// The suggested rectangle of `WM_DPICHANGED` from the edges of the
/// `RECT` its `lParam` points to: `[left, top, right, bottom]`.
#[must_use]
pub fn suggested_rect(edges: [i32; 4]) -> SuggestedRect {
    let [left, top, right, bottom] = edges;
    let span = |from: i32, to: i32| {
        u32::try_from((i64::from(to) - i64::from(from)).max(0)).unwrap_or(u32::MAX)
    };
    SuggestedRect {
        x: left,
        y: top,
        width: span(left, right),
        height: span(top, bottom),
    }
}

/// Physical pixels per logical pixel at `dpi`; 1 for a zero DPI.
#[must_use]
pub fn scale_from_dpi(dpi: u32) -> f32 {
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / BASE_DPI as f32
    }
}

/// `logical` pixels in physical pixels at `dpi`, rounded half up like
/// `MulDiv`, saturating; a zero DPI keeps the size.
#[must_use]
pub fn logical_to_physical(logical: u32, dpi: u32) -> u32 {
    if dpi == 0 {
        return logical;
    }
    let base = u64::from(BASE_DPI);
    let scaled = (u64::from(logical) * u64::from(dpi) + base / 2) / base;
    u32::try_from(scaled).unwrap_or(u32::MAX)
}

/// The metrics of a `width × height` physical client area at `dpi`.
#[must_use]
pub fn window_metrics(width: u32, height: u32, dpi: u32) -> WindowMetrics {
    let scale = scale_from_dpi(dpi);
    WindowMetrics {
        width: width as f32 / scale,
        height: height as f32 / scale,
        scale,
    }
}

/// Decodes the window message `message` with its parameters.
#[must_use]
pub fn decode(message: u32, wparam: usize, lparam: isize) -> WindowMessage {
    match message {
        WM_SIZE if wparam == SIZE_MINIMIZED => WindowMessage::Minimized,
        WM_SIZE => {
            let (width, height) = size_from_lparam(lparam);
            WindowMessage::Resize { width, height }
        }
        WM_DPICHANGED => WindowMessage::DpiChanged {
            dpi: dpi_from_wparam(wparam),
        },
        WM_CLOSE => WindowMessage::Close,
        WM_QUERYENDSESSION => WindowMessage::QueryEndSession,
        WM_ENDSESSION => WindowMessage::EndSession {
            ending: wparam != 0,
        },
        _ => WindowMessage::Other,
    }
}

// --- Keyboard and pointer (T190) ---

/// `WM_KEYDOWN`.
pub const WM_KEYDOWN: u32 = 0x0100;
/// `WM_KEYUP`.
pub const WM_KEYUP: u32 = 0x0101;
/// `WM_CHAR`.
pub const WM_CHAR: u32 = 0x0102;
/// `WM_SYSKEYDOWN`: a key down with Alt held, or F10.
pub const WM_SYSKEYDOWN: u32 = 0x0104;
/// `WM_SYSKEYUP`.
pub const WM_SYSKEYUP: u32 = 0x0105;
/// `WM_SYSCHAR`.
pub const WM_SYSCHAR: u32 = 0x0106;
/// `WM_MOUSEWHEEL`.
pub const WM_MOUSEWHEEL: u32 = 0x020A;
/// `WM_MOUSEHWHEEL`.
pub const WM_MOUSEHWHEEL: u32 = 0x020E;
/// `WM_POINTERUPDATE`.
pub const WM_POINTERUPDATE: u32 = 0x0245;
/// `WM_POINTERDOWN`.
pub const WM_POINTERDOWN: u32 = 0x0246;
/// `WM_POINTERUP`.
pub const WM_POINTERUP: u32 = 0x0247;
/// Wheel units of one notch.
pub const WHEEL_DELTA: f32 = 120.0;

/// `VK_BACK`.
pub const VK_BACK: u16 = 0x08;
/// `VK_TAB`.
pub const VK_TAB: u16 = 0x09;
/// `VK_RETURN`.
pub const VK_RETURN: u16 = 0x0D;
/// `VK_SHIFT`: either Shift.
pub const VK_SHIFT: u16 = 0x10;
/// `VK_CONTROL`: either Ctrl.
pub const VK_CONTROL: u16 = 0x11;
/// `VK_MENU`: either Alt.
pub const VK_MENU: u16 = 0x12;
/// `VK_ESCAPE`.
pub const VK_ESCAPE: u16 = 0x1B;
/// `VK_SPACE`.
pub const VK_SPACE: u16 = 0x20;
/// `VK_END`.
pub const VK_END: u16 = 0x23;
/// `VK_HOME`.
pub const VK_HOME: u16 = 0x24;
/// `VK_LEFT`.
pub const VK_LEFT: u16 = 0x25;
/// `VK_UP`.
pub const VK_UP: u16 = 0x26;
/// `VK_RIGHT`.
pub const VK_RIGHT: u16 = 0x27;
/// `VK_DOWN`.
pub const VK_DOWN: u16 = 0x28;
/// `VK_DELETE`.
pub const VK_DELETE: u16 = 0x2E;
/// `VK_LSHIFT`.
pub const VK_LSHIFT: u16 = 0xA0;
/// `VK_RSHIFT`.
pub const VK_RSHIFT: u16 = 0xA1;
/// `VK_LCONTROL`.
pub const VK_LCONTROL: u16 = 0xA2;
/// `VK_RCONTROL`.
pub const VK_RCONTROL: u16 = 0xA3;
/// `VK_LMENU`.
pub const VK_LMENU: u16 = 0xA4;
/// `VK_RMENU`.
pub const VK_RMENU: u16 = 0xA5;
/// `VK_OEM_4`: `[` on US layouts.
pub const VK_OEM_4: u16 = 0xDB;
/// `VK_OEM_6`: `]` on US layouts.
pub const VK_OEM_6: u16 = 0xDD;

/// The `RawKey` of virtual key `wparam`; `lparam` gives the extended flag
/// (bit 24) and the scan code (bits 16..24) that tell the modifier sides.
#[must_use]
pub fn raw_key(wparam: usize, lparam: isize) -> RawKey {
    let vk = (wparam & 0xFFFF) as u16;
    let extended = is_extended(lparam);
    match vk {
        0x41..=0x5A => RawKey::Letter(char::from(vk as u8)),
        0x30..=0x39 => RawKey::Digit(vk as u8 - 0x30),
        VK_ESCAPE => RawKey::Escape,
        VK_SPACE => RawKey::Space,
        VK_TAB => RawKey::Tab,
        VK_BACK => RawKey::Backspace,
        VK_DELETE => RawKey::Delete,
        VK_RETURN => RawKey::Enter,
        VK_HOME => RawKey::Home,
        VK_END => RawKey::End,
        VK_LEFT => RawKey::ArrowLeft,
        VK_UP => RawKey::ArrowUp,
        VK_RIGHT => RawKey::ArrowRight,
        VK_DOWN => RawKey::ArrowDown,
        VK_OEM_4 => RawKey::BracketLeft,
        VK_OEM_6 => RawKey::BracketRight,
        VK_SHIFT if scan_code(lparam) == RIGHT_SHIFT_SCAN => RawKey::RightShift,
        VK_SHIFT | VK_LSHIFT => RawKey::LeftShift,
        VK_RSHIFT => RawKey::RightShift,
        VK_CONTROL if extended => RawKey::RightControl,
        VK_CONTROL | VK_LCONTROL => RawKey::LeftControl,
        VK_RCONTROL => RawKey::RightControl,
        VK_MENU if extended => RawKey::RightAlt,
        VK_MENU | VK_LMENU => RawKey::LeftAlt,
        VK_RMENU => RawKey::RightAlt,
        _ => RawKey::Other(u32::from(vk)),
    }
}

/// The scan code of the right Shift.
const RIGHT_SHIFT_SCAN: u8 = 0x36;

/// The scan code in bits 16..24 of a key message's `lParam`.
fn scan_code(lparam: isize) -> u8 {
    ((lparam >> 16) & 0xFF) as u8
}

/// The extended-key flag, bit 24 of a key message's `lParam`.
fn is_extended(lparam: isize) -> bool {
    (lparam >> 24) & 1 == 1
}

/// Whether the key message's `lParam` has the repeat flag (bit 30).
#[must_use]
pub fn repeat_from_lparam(lparam: isize) -> bool {
    (lparam >> 30) & 1 == 1
}

/// Whether `message` is a key down (`WM_KEYDOWN` or `WM_SYSKEYDOWN`).
fn is_key_down(message: u32) -> bool {
    message == WM_KEYDOWN || message == WM_SYSKEYDOWN
}

/// Whether `message` is a key up (`WM_KEYUP` or `WM_SYSKEYUP`).
fn is_key_up(message: u32) -> bool {
    message == WM_KEYUP || message == WM_SYSKEYUP
}

/// A key message as the window thread receives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyMessage {
    /// `WM_KEYDOWN`, `WM_KEYUP`, `WM_SYSKEYDOWN` or `WM_SYSKEYUP`.
    pub message: u32,
    /// The virtual key.
    pub wparam: usize,
    /// Repeat count, scan code and flags.
    pub lparam: isize,
    /// The message time (`GetMessageTime`).
    pub time: u32,
}

/// Whether `ctrl` is the synthetic left Ctrl down Windows sends before
/// the right Alt of `AltGr`: `next` is an extended Alt down with the same
/// time.
#[must_use]
pub fn is_altgr_ctrl(ctrl: &KeyMessage, next: Option<&KeyMessage>) -> bool {
    let is_left_ctrl_down = is_key_down(ctrl.message)
        && ctrl.wparam == usize::from(VK_CONTROL)
        && !is_extended(ctrl.lparam);
    next.is_some_and(|alt| {
        is_left_ctrl_down
            && is_key_down(alt.message)
            && alt.wparam == usize::from(VK_MENU)
            && is_extended(alt.lparam)
            && alt.time == ctrl.time
    })
}

/// Joins UTF-16 units of `WM_CHAR` into characters.
#[derive(Debug, Default)]
pub struct Utf16Joiner {
    /// A high surrogate waiting for its low half.
    high: Option<u16>,
}

impl Utf16Joiner {
    /// The character `unit` completes, if any: a high surrogate waits, a
    /// low one after it joins, a lone low one is dropped.
    pub fn push(&mut self, unit: u16) -> Option<char> {
        match unit {
            0xD800..=0xDBFF => {
                self.high = Some(unit);
                None
            }
            0xDC00..=0xDFFF => {
                let high = self.high.take()?;
                char::decode_utf16([high, unit]).next()?.ok()
            }
            _ => {
                self.high = None;
                char::from_u32(u32::from(unit))
            }
        }
    }
}

/// Held modifiers and `AltGr`, tracked from the key messages, and the text
/// joiner.
#[derive(Debug, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct KeyboardState {
    /// A Shift is held.
    shift: bool,
    /// A real Ctrl is held.
    ctrl: bool,
    /// A real Alt is held.
    alt: bool,
    /// `AltGr` is held (its synthetic Ctrl was swallowed).
    altgr: bool,
    /// Joins `WM_CHAR` surrogate pairs.
    joiner: Utf16Joiner,
}

impl KeyboardState {
    /// The `RawEvent::Key` of `message`, with `next` the message after it
    /// (for `AltGr`); `None` for the `AltGr` Ctrl and other messages.
    pub fn key(&mut self, message: &KeyMessage, next: Option<&KeyMessage>) -> Option<RawEvent> {
        let down = is_key_down(message.message);
        if !down && !is_key_up(message.message) {
            return None;
        }
        if is_altgr_ctrl(message, next) {
            self.altgr = true;
            return None;
        }
        let key = raw_key(message.wparam, message.lparam);
        match key {
            RawKey::LeftControl if self.altgr && !down => return None,
            RawKey::RightAlt if self.altgr => {
                if !down {
                    self.altgr = false;
                }
            }
            RawKey::LeftShift | RawKey::RightShift => self.shift = down,
            RawKey::LeftControl | RawKey::RightControl => self.ctrl = down,
            RawKey::LeftAlt | RawKey::RightAlt => self.alt = down,
            RawKey::Letter(_)
            | RawKey::Digit(_)
            | RawKey::Escape
            | RawKey::Space
            | RawKey::Tab
            | RawKey::Backspace
            | RawKey::Delete
            | RawKey::Enter
            | RawKey::Home
            | RawKey::End
            | RawKey::ArrowLeft
            | RawKey::ArrowRight
            | RawKey::ArrowUp
            | RawKey::ArrowDown
            | RawKey::BracketLeft
            | RawKey::BracketRight
            | RawKey::Other(_) => {}
        }
        Some(RawEvent::Key {
            key,
            mods: self.mods(),
            down,
            repeat: down && repeat_from_lparam(message.lparam),
        })
    }

    /// The `RawEvent::Char` of one UTF-16 unit of `WM_CHAR`/`WM_SYSCHAR`;
    /// `None` for half a pair, a lone surrogate or a control character.
    pub fn text(&mut self, wparam: usize, lparam: isize) -> Option<RawEvent> {
        let ch = self.joiner.push((wparam & 0xFFFF) as u16)?;
        if ch.is_control() {
            return None;
        }
        Some(RawEvent::Char {
            ch,
            mods: self.mods(),
            repeat: repeat_from_lparam(lparam),
        })
    }

    /// Forgets held modifiers, `AltGr` and half a surrogate pair.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The modifiers held now; `AltGr` reports neither Ctrl nor Alt.
    fn mods(&self) -> RawMods {
        RawMods {
            shift: self.shift,
            ctrl: self.ctrl,
            alt: self.alt,
        }
    }
}

/// The `WM_POINTER*` screen point in `lparam` minus the client `origin`,
/// in physical pixels.
#[must_use]
pub fn client_point(lparam: isize, origin: (i32, i32)) -> (f32, f32) {
    let x = i32::from(((lparam & 0xFFFF) as u16).cast_signed());
    let y = i32::from((((lparam >> 16) & 0xFFFF) as u16).cast_signed());
    ((x - origin.0) as f32, (y - origin.1) as f32)
}

/// The signed high word of `wparam` (`GET_WHEEL_DELTA_WPARAM`).
fn high_word(wparam: usize) -> u16 {
    ((wparam >> 16) & 0xFFFF) as u16
}

/// The pressed buttons of a `WM_POINTER*` `wparam` as bits 0..5 (first
/// to fifth button).
#[must_use]
pub fn pointer_buttons(wparam: usize) -> u8 {
    ((high_word(wparam) >> 4) & 0x1F) as u8
}

/// The last mouse point and buttons, to turn `WM_POINTER*` into moves
/// and button changes.
#[derive(Debug, Default)]
pub struct PointerState {
    /// The last point, `None` before the first message.
    last: Option<(f32, f32)>,
    /// The last pressed buttons, bits as [`pointer_buttons`].
    buttons: u8,
}

impl PointerState {
    /// Pushes to `out` a move when `(x, y)` changed, then one button event
    /// per changed bit of `buttons`.
    pub fn update(&mut self, buttons: u8, x: f32, y: f32, out: &mut Vec<RawEvent>) {
        let moved = self
            .last
            .is_none_or(|(lx, ly)| lx.to_bits() != x.to_bits() || ly.to_bits() != y.to_bits());
        if moved {
            out.push(RawEvent::PointerMove { x, y });
            self.last = Some((x, y));
        }
        let changed = buttons ^ self.buttons;
        for bit in 0..5u8 {
            if changed & (1 << bit) == 0 {
                continue;
            }
            let button = match bit {
                0 => RawButton::Left,
                1 => RawButton::Right,
                2 => RawButton::Middle,
                _ => RawButton::Other,
            };
            out.push(RawEvent::Button {
                button,
                x,
                y,
                down: buttons & (1 << bit) != 0,
            });
        }
        self.buttons = buttons;
    }
}

/// The `RawEvent::Wheel` of `WM_MOUSEWHEEL`/`WM_MOUSEHWHEEL`, in
/// unrounded notches; `None` for other messages or a zero delta.
#[must_use]
pub fn wheel(message: u32, wparam: usize) -> Option<RawEvent> {
    let delta = high_word(wparam).cast_signed();
    if delta == 0 {
        return None;
    }
    let notches = f32::from(delta) / WHEEL_DELTA;
    match message {
        WM_MOUSEWHEEL => Some(RawEvent::Wheel {
            dx: 0.0,
            dy: notches,
        }),
        WM_MOUSEHWHEEL => Some(RawEvent::Wheel {
            dx: -notches,
            dy: 0.0,
        }),
        _ => None,
    }
}

/// The largest raw pen pressure of `POINTER_PEN_INFO`.
pub const PEN_PRESSURE_MAX: u32 = 1024;

/// The raw pen `pressure` as `RawEvent::Tablet` pressure: `raw / 1024`,
/// clamped to `0..=1`.
#[must_use]
pub fn pen_pressure(raw: u32) -> f32 {
    let raw = raw.min(PEN_PRESSURE_MAX);
    // Both values are at most 1024, exact in f32.
    #[expect(clippy::cast_precision_loss, reason = "values <= 1024 are exact")]
    let p = raw as f32 / PEN_PRESSURE_MAX as f32;
    p
}

/// One `POINTER_PEN_INFO` sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PenSample {
    /// Screen x in physical pixels (`ptPixelLocation`).
    pub x: i32,
    /// Screen y in physical pixels (`ptPixelLocation`).
    pub y: i32,
    /// Raw pressure, `0..=PEN_PRESSURE_MAX`.
    pub pressure: u32,
    /// `POINTER_FLAG_INCONTACT`.
    pub contact: bool,
    /// `PEN_FLAG_BARREL`.
    pub barrel: bool,
}

/// The pen contact and barrel button seen last, to turn pen samples into
/// `Tablet`, move and button events.
#[derive(Debug, Default)]
pub struct PenState {
    /// The pen touched the surface at the last sample.
    contact: bool,
    /// The barrel button was pressed at the last sample.
    barrel: bool,
}

impl PenState {
    /// Pushes to `out` the events of `newest_first` (the order of
    /// `GetPointerPenInfoHistory`), oldest sample first, relative to the
    /// client `origin`.
    pub fn history(
        &mut self,
        newest_first: &[PenSample],
        origin: (i32, i32),
        out: &mut Vec<RawEvent>,
    ) {
        for sample in newest_first.iter().rev() {
            #[expect(clippy::cast_precision_loss, reason = "pixel coordinates")]
            let (x, y) = (
                sample.x.saturating_sub(origin.0) as f32,
                sample.y.saturating_sub(origin.1) as f32,
            );
            let pressure = if sample.contact {
                pen_pressure(sample.pressure)
            } else {
                0.0
            };
            let tablet = RawEvent::Tablet { x, y, pressure };
            out.push(tablet);
            out.push(RawEvent::PointerMove { x, y });
            if sample.contact != self.contact {
                self.contact = sample.contact;
                out.push(tablet);
                out.push(RawEvent::Button {
                    button: RawButton::Left,
                    x,
                    y,
                    down: sample.contact,
                });
            }
            if sample.barrel != self.barrel {
                self.barrel = sample.barrel;
                out.push(tablet);
                out.push(RawEvent::Button {
                    button: RawButton::Right,
                    x,
                    y,
                    down: sample.barrel,
                });
            }
        }
    }

    /// Forgets the contact and the barrel button (capture or focus lost).
    pub fn reset(&mut self) {
        self.contact = false;
        self.barrel = false;
    }
}

/// The name of a pen device from its UTF-16 `productString`, up to the
/// first NUL; `"Windows Ink pen"` when empty.
#[must_use]
pub fn pen_device_name(product: &[u16]) -> String {
    let end = product
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(product.len());
    let name = String::from_utf16_lossy(&product[..end]);
    if name.is_empty() {
        "Windows Ink pen".to_owned()
    } else {
        name
    }
}

/// How many times `OpenClipboard` is tried before the error is returned.
pub const CLIPBOARD_ATTEMPTS: u32 = 20;

/// The pause between two `OpenClipboard` attempts, in milliseconds.
pub const CLIPBOARD_RETRY_MS: u64 = 25;

/// A packed `CF_DIBV5` (`BITMAPV5HEADER` then bottom-up BGRA rows,
/// straight alpha) of a `width` × `height` RGBA image; `None` when the size
/// is zero, does not match `rgba` or overflows.
#[must_use]
pub fn dibv5_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    const HEADER: usize = 124;
    if width == 0 || height == 0 {
        return None;
    }
    let w = i32::try_from(width).ok()?;
    let h = i32::try_from(height).ok()?;
    let size = width.checked_mul(height)?.checked_mul(4)?;
    i32::try_from(size).ok()?;
    let row = usize::try_from(width).ok()?.checked_mul(4)?;
    if rgba.len() != usize::try_from(size).ok()? {
        return None;
    }
    let mut out = Vec::with_capacity(HEADER + rgba.len());
    out.extend_from_slice(&124u32.to_le_bytes()); // bV5Size
    out.extend_from_slice(&w.to_le_bytes()); // bV5Width
    out.extend_from_slice(&h.to_le_bytes()); // bV5Height (bottom-up)
    out.extend_from_slice(&1u16.to_le_bytes()); // bV5Planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bV5BitCount
    out.extend_from_slice(&3u32.to_le_bytes()); // BI_BITFIELDS
    out.extend_from_slice(&size.to_le_bytes()); // bV5SizeImage
    out.extend_from_slice(&[0; 8]); // pels per meter
    out.extend_from_slice(&[0; 8]); // colours used, important
    for mask in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000] {
        out.extend_from_slice(&mask.to_le_bytes());
    }
    out.extend_from_slice(&0x7352_4742u32.to_le_bytes()); // LCS_sRGB
    out.extend_from_slice(&[0; 36]); // endpoints
    out.extend_from_slice(&[0; 12]); // gammas
    out.extend_from_slice(&4u32.to_le_bytes()); // LCS_GM_IMAGES
    out.extend_from_slice(&[0; 12]); // profile data, size, reserved
    debug_assert_eq!(out.len(), HEADER);
    for line in rgba.chunks_exact(row).rev() {
        for &[r, g, b, a] in line.as_chunks::<4>().0 {
            out.extend_from_slice(&[b, g, r, a]);
        }
    }
    Some(out)
}
