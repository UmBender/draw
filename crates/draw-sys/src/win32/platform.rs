//! `Win32Platform`: the app thread's side of the window thread
//! (ADR-T187-4). Only the window part of `Platform` is in; input comes with
//! T190 and T191.

#![allow(unsafe_code)]

use std::fmt;
use std::future::{Future, ready};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetWindowTextW, IsWindow, PostMessageW,
};

use super::decode::{WM_CLOSE, WM_ENDSESSION, WM_QUERYENDSESSION, window_metrics};
use super::event::wait_any;
use super::window::{
    self, FromWindow, Shared, WM_APP_DPI, WM_APP_MODAL, WM_APP_MODAL_END, WM_APP_RESIZE,
    WM_APP_STOP, client_size_of, hwnd_from,
};
use crate::platform::{Platform, RawEvent, WindowMetrics};

/// The longest `next_frame` waits for an event while there is no swap
/// chain to pace it (T189 adds the frame-latency handle).
const FRAME_WAIT: Duration = Duration::from_millis(16);

/// Why the window could not open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Win32Error {
    /// The step that failed.
    pub step: &'static str,
    /// What Windows or the thread said.
    pub detail: String,
}

impl Win32Error {
    /// An error of `step` described by `error`.
    pub(crate) fn new(step: &'static str, error: &impl fmt::Display) -> Self {
        Self {
            step,
            detail: error.to_string(),
        }
    }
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
        self.shared.wake.set();
    }
}

/// Whether and why the app should leave its loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Closing {
    /// Nobody asked.
    Open,
    /// The user or the system asked to close the window.
    Requested,
    /// The session ends (ADR-T188-1).
    SessionEnding,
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
    closing: Closing,
    minimized: bool,
    update_scheduled: bool,
    /// The platform's own duplicate of the swap chain's frame-latency
    /// waitable object, as its raw `HANDLE` value; closed on drop
    /// (ADR-T189-1).
    latency: Option<usize>,
}

impl Win32Platform {
    /// Opens a window titled `title` of window class `class`, 1280×800
    /// logical pixels at its monitor's DPI, on a new window thread.
    ///
    /// # Errors
    /// [`Win32Error`] if the event, the thread, the class or the window
    /// cannot be created.
    pub fn open(title: &str, class: &str) -> Result<Self, Win32Error> {
        window::init_process();
        let shared = Arc::new(Shared::new()?);
        let (sender, events) = mpsc::channel();
        let (thread, ready) = window::spawn(
            title.to_owned(),
            class.to_owned(),
            Arc::clone(&shared),
            sender,
        )?;
        Ok(Self {
            hwnd: ready.hwnd,
            events,
            shared,
            thread: Some(thread),
            size: client_size_of(hwnd_from(ready.hwnd)),
            dpi: ready.dpi,
            requested: ready.requested,
            dark: ready.dark,
            closing: Closing::Open,
            minimized: false,
            update_scheduled: false,
            latency: None,
        })
    }

    /// Makes [`Platform::next_frame`] wait on the frame-latency waitable
    /// object `handle` (a raw `HANDLE` from the Direct3D swap chain), at
    /// most one second, instead of its timer: at most one frame is queued
    /// (ADR-T189-1). The platform keeps its own duplicate, so the swap
    /// chain may go first; `None` goes back to the timer.
    ///
    /// # Errors
    /// [`Win32Error`] if the handle cannot be duplicated.
    pub fn set_frame_latency_handle(&mut self, handle: Option<usize>) -> Result<(), Win32Error> {
        let _ = handle;
        todo!()
    }

    /// Whether [`Platform::next_frame`] waits on a frame-latency handle.
    #[must_use]
    pub fn waits_on_frame_latency(&self) -> bool {
        self.latency.is_some()
    }

    /// The `HWND`, as its raw value (see [`is_window`]).
    #[must_use]
    pub fn handle(&self) -> usize {
        self.hwnd
    }

    /// The window's title. Asks the window thread, so it waits while that
    /// thread is busy.
    #[must_use]
    pub fn title(&self) -> String {
        let mut buffer = [0u16; 512];
        // TEST: win32_window_opens_with_title_and_logical_size
        // SAFETY: `buffer` is live and writable for its whole length; a
        // stale handle returns 0.
        let length = unsafe { GetWindowTextW(hwnd_from(self.hwnd), &mut buffer) };
        let length = usize::try_from(length).unwrap_or(0).min(buffer.len());
        String::from_utf16_lossy(&buffer[..length])
    }

    /// The name of the window's class.
    #[must_use]
    pub fn class_name(&self) -> String {
        let mut buffer = [0u16; 256];
        // TEST: win32_window_opens_with_title_and_logical_size
        // SAFETY: `buffer` is live and writable for its whole length; a
        // stale handle returns 0.
        let length = unsafe { GetClassNameW(hwnd_from(self.hwnd), &mut buffer) };
        let length = usize::try_from(length).unwrap_or(0).min(buffer.len());
        String::from_utf16_lossy(&buffer[..length])
    }

    /// The window's DPI, as of the last [`Platform::poll`].
    #[must_use]
    pub fn dpi(&self) -> u32 {
        self.dpi
    }

    /// The client area in physical pixels, read from Windows now.
    #[must_use]
    pub fn client_size(&self) -> (u32, u32) {
        client_size_of(hwnd_from(self.hwnd))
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
        self.closing != Closing::Open
    }

    /// Whether the session ends: flush, then drop the platform within 5
    /// seconds (ADR-T188-1).
    #[must_use]
    pub fn session_ending(&self) -> bool {
        self.closing == Closing::SessionEnding
    }

    /// Whether the window thread is in a nested (modal) message loop.
    #[must_use]
    pub fn in_modal_loop(&self) -> bool {
        self.shared.modal.load(Ordering::SeqCst)
    }

    /// Asks the window thread to make the client area `width × height`
    /// logical pixels; a `Resize` follows.
    pub fn set_logical_size(&self, width: u32, height: u32) {
        self.post(
            WM_APP_RESIZE,
            width as usize,
            isize::try_from(height).unwrap_or(isize::MAX),
        );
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
        match message {
            Simulated::Close => self.post(WM_CLOSE, 0, 0),
            Simulated::EndSession => {
                self.post(WM_QUERYENDSESSION, 0, 0);
                self.post(WM_ENDSESSION, 1, 0);
            }
            Simulated::DpiChanged(dpi) => self.post(WM_APP_DPI, dpi as usize, 0),
            Simulated::EnterModalLoop => self.post(WM_APP_MODAL, 0, 0),
            Simulated::LeaveModalLoop => self.post(WM_APP_MODAL_END, 0, 0),
        }
    }

    /// Posts `message` to the window thread without waiting for it.
    fn post(&self, message: u32, wparam: usize, lparam: isize) {
        // TEST: win32_close_sets_close_requested
        // SAFETY: posting copies the plain parameters into the window
        // thread's queue; a stale handle only fails.
        let _ = unsafe {
            PostMessageW(
                Some(hwnd_from(self.hwnd)),
                message,
                WPARAM(wparam),
                LPARAM(lparam),
            )
        };
    }
}

impl Drop for Win32Platform {
    fn drop(&mut self) {
        // Release a window thread waiting for the flush (ADR-T188-1), then
        // stop it and wait until it has destroyed the window.
        self.shared.flushed.set();
        self.post(WM_APP_STOP, 0, 0);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Whether `handle` (from [`Win32Platform::handle`]) is still a window.
#[must_use]
pub fn is_window(handle: usize) -> bool {
    // TEST: win32_drop_joins_the_window_thread
    // SAFETY: `IsWindow` accepts any value and only reads.
    unsafe { IsWindow(Some(hwnd_from(handle))) }.as_bool()
}

impl Platform for Win32Platform {
    fn poll(&mut self, out: &mut Vec<RawEvent>) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                FromWindow::Resize { width, height, dpi } => {
                    self.minimized = false;
                    if width == 0 || height == 0 || ((width, height), dpi) == (self.size, self.dpi)
                    {
                        continue;
                    }
                    self.size = (width, height);
                    self.dpi = dpi;
                    out.push(RawEvent::Resize(window_metrics(width, height, dpi)));
                }
                FromWindow::Minimized => self.minimized = true,
                FromWindow::Close => {
                    if self.closing == Closing::Open {
                        self.closing = Closing::Requested;
                    }
                }
                FromWindow::Quit => self.closing = Closing::SessionEnding,
            }
        }
    }

    fn window(&mut self) -> WindowMetrics {
        window_metrics(self.size.0, self.size.1, self.dpi)
    }

    fn clipboard_text(&mut self) -> Option<String> {
        // The clipboard comes with T191.
        None
    }

    fn set_clipboard_text(&mut self, _text: &str) {
        // The clipboard comes with T191.
    }

    fn set_clipboard_png(&mut self, _png: &[u8]) {
        // The clipboard comes with T191.
    }

    fn schedule_update(&mut self) {
        self.update_scheduled = true;
    }

    fn paused(&self) -> bool {
        self.minimized
    }

    fn next_frame(&mut self) -> impl Future<Output = ()> {
        if !std::mem::take(&mut self.update_scheduled) && !self.close_requested() {
            wait_any(&[&self.shared.wake], Some(FRAME_WAIT));
        }
        ready(())
    }

    fn next_idle(&mut self) -> impl Future<Output = ()> {
        if !std::mem::take(&mut self.update_scheduled) && !self.close_requested() {
            wait_any(&[&self.shared.wake], None);
        }
        ready(())
    }
}
