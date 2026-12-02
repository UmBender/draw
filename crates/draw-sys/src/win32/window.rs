//! The window thread (ADR-T187-4): it owns the `HWND`, pumps its
//! messages and hands what the app needs to the app thread over a channel
//! plus an auto-reset event. It never waits on the app thread, except a
//! bounded wait for the flush at the end of a session (ADR-T188-1).

#![allow(unsafe_code)]

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;

use super::event::Event;
use super::platform::Win32Error;

/// Private message: destroy the window and end the thread.
pub(crate) const WM_APP_STOP: u32 = 0x8000 + 1;
/// Private message: resize the client area to `wParam × lParam` logical
/// pixels.
pub(crate) const WM_APP_RESIZE: u32 = 0x8000 + 2;
/// Private message: act as if the monitor changed to `wParam` DPI.
pub(crate) const WM_APP_DPI: u32 = 0x8000 + 3;
/// Private message: run a nested message loop, as `DefWindowProc` does
/// while the user drags the window.
pub(crate) const WM_APP_MODAL: u32 = 0x8000 + 4;
/// Private message: leave the nested loop of [`WM_APP_MODAL`].
pub(crate) const WM_APP_MODAL_END: u32 = 0x8000 + 5;

/// What the window thread tells the app thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FromWindow {
    /// The client area is `width × height` physical pixels at `dpi`.
    Resize {
        /// Client width in physical pixels.
        width: u32,
        /// Client height in physical pixels.
        height: u32,
        /// The window's DPI.
        dpi: u32,
    },
    /// The window was minimized.
    Minimized,
    /// The user or the system asked to close the window.
    Close,
    /// The session ends: flush and quit (ADR-T188-1).
    Quit,
}

/// State both threads hold.
#[derive(Debug)]
pub(crate) struct Shared {
    /// Set by the window thread after each [`FromWindow`] it sends.
    pub(crate) wake: Event,
    /// Set by the app thread once it has flushed (ADR-T188-1).
    pub(crate) flushed: Event,
    /// Whether the window thread is in a nested (modal) message loop.
    pub(crate) modal: AtomicBool,
}

/// What the window thread reports once its window is shown.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ready {
    /// The `HWND`, as its raw value.
    pub(crate) hwnd: usize,
    /// The window's DPI.
    pub(crate) dpi: u32,
    /// The client size asked for, in physical pixels.
    pub(crate) requested: (u32, u32),
    /// Whether the dark title bar was applied.
    pub(crate) dark: bool,
}

/// Starts the window thread with a window titled `title` of class
/// `class`; returns once the window is shown.
pub(crate) fn spawn(
    title: String,
    class: String,
    shared: Arc<Shared>,
    events: Sender<FromWindow>,
) -> Result<(JoinHandle<()>, Ready), Win32Error> {
    todo!("{title} {class} {shared:?} {events:?}")
}
