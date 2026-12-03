//! Pure decoders of the Win32 window messages the window thread handles
//! (T188). No Windows types: the numbers are the documented ones, so the
//! tests run on every OS.

use crate::platform::{RawEvent, RawKey, WindowMetrics};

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
    let _ = (wparam, lparam);
    todo!("T190 behaviour")
}

/// Whether the key message's `lParam` has the repeat flag (bit 30).
#[must_use]
pub fn repeat_from_lparam(lparam: isize) -> bool {
    let _ = lparam;
    todo!("T190 behaviour")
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
/// the right Alt of AltGr: `next` is an extended Alt down with the same
/// time.
#[must_use]
pub fn is_altgr_ctrl(ctrl: &KeyMessage, next: Option<&KeyMessage>) -> bool {
    let _ = (ctrl, next);
    todo!("T190 behaviour")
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
        let _ = (unit, self.high);
        todo!("T190 behaviour")
    }
}

/// Held modifiers and AltGr, tracked from the key messages, and the text
/// joiner.
#[derive(Debug, Default)]
pub struct KeyboardState {
    /// A Shift is held.
    shift: bool,
    /// A real Ctrl is held.
    ctrl: bool,
    /// A real Alt is held.
    alt: bool,
    /// AltGr is held (its synthetic Ctrl was swallowed).
    altgr: bool,
    /// Joins `WM_CHAR` surrogate pairs.
    joiner: Utf16Joiner,
}

impl KeyboardState {
    /// The `RawEvent::Key` of `message`, with `next` the message after it
    /// (for AltGr); `None` for the AltGr Ctrl and other messages.
    pub fn key(&mut self, message: &KeyMessage, next: Option<&KeyMessage>) -> Option<RawEvent> {
        let _ = (message, next, self.shift, self.ctrl, self.alt, self.altgr);
        todo!("T190 behaviour")
    }

    /// The `RawEvent::Char` of one UTF-16 unit of `WM_CHAR`/`WM_SYSCHAR`;
    /// `None` for half a pair, a lone surrogate or a control character.
    pub fn text(&mut self, wparam: usize, lparam: isize) -> Option<RawEvent> {
        let _ = (wparam, lparam, &self.joiner);
        todo!("T190 behaviour")
    }

    /// Forgets held modifiers, AltGr and half a surrogate pair.
    pub fn reset(&mut self) {
        todo!("T190 behaviour")
    }
}

/// The `WM_POINTER*` screen point in `lparam` minus the client `origin`,
/// in physical pixels.
#[must_use]
pub fn client_point(lparam: isize, origin: (i32, i32)) -> (f32, f32) {
    let _ = (lparam, origin);
    todo!("T190 behaviour")
}

/// The pressed buttons of a `WM_POINTER*` `wparam` as bits 0..5 (first
/// to fifth button).
#[must_use]
pub fn pointer_buttons(wparam: usize) -> u8 {
    let _ = wparam;
    todo!("T190 behaviour")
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
        let _ = (buttons, x, y, out, self.last, self.buttons);
        todo!("T190 behaviour")
    }
}

/// The `RawEvent::Wheel` of `WM_MOUSEWHEEL`/`WM_MOUSEHWHEEL`, in
/// unrounded notches; `None` for other messages or a zero delta.
#[must_use]
pub fn wheel(message: u32, wparam: usize) -> Option<RawEvent> {
    let _ = (message, wparam);
    todo!("T190 behaviour")
}
