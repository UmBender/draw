//! Pure decoders of the Win32 window messages the window thread handles
//! (T188). No Windows types: the numbers are the documented ones, so the
//! tests run on every OS.

use crate::platform::WindowMetrics;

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
