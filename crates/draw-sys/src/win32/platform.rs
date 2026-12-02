//! `Win32Platform`: the app thread's side of the window thread
//! (ADR-T187-4). Only the window part of `Platform` is in; input comes with
//! T190 and T191.

#![allow(unsafe_code)]

use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;

use super::window::{FromWindow, Shared};
use crate::platform::{Platform, RawEvent, WindowMetrics};

/// Why the window could not open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Win32Error {
    /// The step that failed.
    pub step: &'static str,
    /// What Windows or the thread said.
    pub detail: String,
}

impl fmt::Display for Win32Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "win32: {}: {}", self.step, self.detail)
    }
}

impl std::error::Error for Win32Error {}

/// A message Windows would send the window, sent on purpose: the tests and
/// the e2e harness drive the window thread with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Simulated {
    /// `WM_CLOSE`, as from the title bar's close button.
    Close,
    /// `WM_QUERYENDSESSION` then `WM_ENDSESSION`, as at log-off.
    EndSession,
    /// `WM_DPICHANGED` to this DPI, with the window's rectangle scaled to
    /// it, as when the window moves to another monitor.
    DpiChanged(u32),
    /// A nested message loop on the window thread, as while the user
    /// drags or resizes the window.
    EnterModalLoop,
    /// Leaves the loop of [`Simulated::EnterModalLoop`].
    LeaveModalLoop,
}

/// Wakes the app thread's [`Platform::next_idle`] from any thread.
#[derive(Debug, Clone)]
pub struct Win32Waker {
    shared: Arc<Shared>,
}

impl Win32Waker {
    /// Ends the app thread's current or next idle wait.
    pub fn wake(&self) {
        todo!("{:?}", self.shared)
    }
}

/// A Win32 window on its own thread (ADR-T187-4).
#[derive(Debug)]
pub struct Win32Platform {
    hwnd: usize,
    events: Receiver<FromWindow>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    size: (u32, u32),
    dpi: u32,
    requested: (u32, u32),
    dark: bool,
    close: bool,
    ending: bool,
    minimized: bool,
    update_scheduled: bool,
}

impl Win32Platform {
    /// Opens a window titled `title` of window class `class`, 1280×800
    /// logical pixels at its monitor's DPI, on a new window thread.
    ///
    /// # Errors
    /// [`Win32Error`] if the event, the thread, the class or the window
    /// cannot be created.
    pub fn open(title: &str, class: &str) -> Result<Self, Win32Error> {
        todo!("{title} {class}")
    }

    /// The `HWND`, as its raw value (see [`is_window`]).
    #[must_use]
    pub fn handle(&self) -> usize {
        self.hwnd
    }

    /// The window's title.
    #[must_use]
    pub fn title(&self) -> String {
        todo!()
    }

    /// The name of the window's class.
    #[must_use]
    pub fn class_name(&self) -> String {
        todo!()
    }

    /// The window's DPI, as of the last [`Platform::poll`].
    #[must_use]
    pub fn dpi(&self) -> u32 {
        self.dpi
    }

    /// The client area in physical pixels, read from Windows now.
    #[must_use]
    pub fn client_size(&self) -> (u32, u32) {
        todo!()
    }

    /// The client size the window asked for when it opened, in physical
    /// pixels; a small screen may give less.
    #[must_use]
    pub fn requested_size(&self) -> (u32, u32) {
        self.requested
    }

    /// Whether the dark title bar was applied.
    #[must_use]
    pub fn dark_title_bar(&self) -> bool {
        self.dark
    }

    /// Whether the user or the system asked to close the window.
    #[must_use]
    pub fn close_requested(&self) -> bool {
        self.close
    }

    /// Whether the session ends: flush, then drop the platform within 5
    /// seconds (ADR-T188-1).
    #[must_use]
    pub fn session_ending(&self) -> bool {
        self.ending
    }

    /// Whether the window thread is in a nested (modal) message loop.
    #[must_use]
    pub fn in_modal_loop(&self) -> bool {
        todo!()
    }

    /// Asks the window thread to make the client area `width × height`
    /// logical pixels; a `Resize` follows.
    pub fn set_logical_size(&self, width: u32, height: u32) {
        todo!("{width} {height}")
    }

    /// A waker for [`Platform::next_idle`] that other threads can use.
    #[must_use]
    pub fn waker(&self) -> Win32Waker {
        Win32Waker {
            shared: Arc::clone(&self.shared),
        }
    }

    /// Sends the window `message` as Windows would.
    pub fn simulate(&self, message: Simulated) {
        todo!("{message:?}")
    }
}

impl Drop for Win32Platform {
    fn drop(&mut self) {
        todo!()
    }
}

/// Whether `handle` (from [`Win32Platform::handle`]) is still a window.
#[must_use]
pub fn is_window(handle: usize) -> bool {
    todo!("{handle}")
}

impl Platform for Win32Platform {
    fn poll(&mut self, out: &mut Vec<RawEvent>) {
        todo!("{out:?}")
    }

    fn window(&mut self) -> WindowMetrics {
        todo!()
    }

    fn clipboard_text(&mut self) -> Option<String> {
        todo!()
    }

    fn set_clipboard_text(&mut self, text: &str) {
        todo!("{text}")
    }

    fn set_clipboard_png(&mut self, png: &[u8]) {
        todo!("{png:?}")
    }

    fn schedule_update(&mut self) {
        todo!()
    }

    fn paused(&self) -> bool {
        todo!()
    }

    fn next_frame(&mut self) -> impl Future<Output = ()> {
        todo!();
        #[allow(unreachable_code)]
        std::future::ready(())
    }

    fn next_idle(&mut self) -> impl Future<Output = ()> {
        todo!();
        #[allow(unreachable_code)]
        std::future::ready(())
    }
}
