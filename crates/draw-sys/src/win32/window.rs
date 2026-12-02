//! The window thread (ADR-T187-4): it owns the `HWND`, pumps its
//! messages and hands what the app needs to the app thread over a channel
//! plus an auto-reset event. It never waits on the app thread, except a
//! bounded wait for the flush at the end of a session (ADR-T188-1).
//!
//! The window procedure reaches the thread's state through a thread-local
//! that is only ever borrowed shared while messages are dispatched, so a
//! re-entered procedure (a `SetWindowPos` sends `WM_SIZE` at once) cannot
//! trip over a borrow.

#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::iter;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Once};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, RECT, TRUE, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::Pointer::EnableMouseInPointer;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetClientRect, GetMessageW, GetWindowRect, IDC_ARROW, LoadCursorW, MSG,
    PostQuitMessage, RegisterClassExW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER,
    SetWindowPos, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_DESTROY, WNDCLASSEXW,
    WS_OVERLAPPEDWINDOW,
};
use windows::core::BOOL;
use windows::core::PCWSTR;

use super::decode::{
    BASE_DPI, LOGICAL_HEIGHT, LOGICAL_WIDTH, SuggestedRect, WindowMessage, decode,
    logical_to_physical, suggested_rect,
};
use super::event::{Event, wait_any};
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

/// How long the window thread waits for the app's flush when the session
/// ends (ADR-T188-1).
const FLUSH_WAIT: Duration = Duration::from_secs(5);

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

impl Shared {
    /// Fresh state with both events unset.
    pub(crate) fn new() -> Result<Self, Win32Error> {
        let event = || Event::new().map_err(|e| Win32Error::new("CreateEventW", &e));
        Ok(Self {
            wake: event()?,
            flushed: event()?,
            modal: AtomicBool::new(false),
        })
    }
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

/// The window thread's state, reached from the window procedure.
struct Context {
    events: Sender<FromWindow>,
    shared: Arc<Shared>,
    dpi: Cell<u32>,
}

thread_local! {
    static CONTEXT: RefCell<Option<Context>> = const { RefCell::new(None) };
}

/// Runs `f` on this thread's context, if it has one and it is not being
/// replaced.
fn with_context<R>(f: impl FnOnce(&Context) -> R) -> Option<R> {
    CONTEXT
        .try_with(|cell| cell.try_borrow().ok().and_then(|c| c.as_ref().map(f)))
        .ok()
        .flatten()
}

/// Replaces this thread's context.
fn set_context(context: Option<Context>) {
    let _ = CONTEXT.try_with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut() {
            *slot = context;
        }
    });
}

/// Sends `event` to the app thread and wakes it.
fn send(event: FromWindow) {
    with_context(|c| {
        // A closed channel means the app thread is gone; nothing to do.
        let _ = c.events.send(event);
        c.shared.wake.set();
    });
}

/// The DPI the window thread last saw, 96 before the window exists.
fn current_dpi() -> u32 {
    with_context(|c| c.dpi.get()).unwrap_or(BASE_DPI)
}

/// Rebuilds an `HWND` from its raw value.
pub(crate) fn hwnd_from(raw: usize) -> HWND {
    HWND(std::ptr::with_exposed_provenance_mut::<c_void>(raw))
}

/// A NUL-terminated UTF-16 copy of `text`.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(iter::once(0)).collect()
}

/// Per-Monitor V2 DPI awareness and mouse-in-pointer, once per process and
/// before any window exists (T188, T190).
pub(crate) fn init_process() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // TEST: win32_window_opens_with_title_and_logical_size
        // SAFETY: a process-wide setting with a predefined context value;
        // it fails harmlessly when a manifest already set it.
        let _ =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        // TEST: win32_window_opens_with_title_and_logical_size
        // SAFETY: called once, before this process creates any window.
        let _ = unsafe { EnableMouseInPointer(true) };
    });
}

/// The client area of `hwnd` in physical pixels, `(0, 0)` on failure.
pub(crate) fn client_size_of(hwnd: HWND) -> (u32, u32) {
    let mut rect = RECT::default();
    // TEST: win32_window_opens_with_title_and_logical_size
    // SAFETY: `rect` is a live, writable RECT; a stale `hwnd` only fails.
    if unsafe { GetClientRect(hwnd, &raw mut rect) }.is_err() {
        return (0, 0);
    }
    let span = |from: i32, to: i32| u32::try_from(to.saturating_sub(from)).unwrap_or(0);
    (span(rect.left, rect.right), span(rect.top, rect.bottom))
}

/// Starts the window thread with a window titled `title` of class
/// `class`; returns once the window is shown.
pub(crate) fn spawn(
    title: String,
    class: String,
    shared: Arc<Shared>,
    events: Sender<FromWindow>,
) -> Result<(JoinHandle<()>, Ready), Win32Error> {
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let thread = thread::Builder::new()
        .name("draw-window".to_owned())
        .spawn(move || {
            set_context(Some(Context {
                events,
                shared,
                dpi: Cell::new(BASE_DPI),
            }));
            match create(&title, &class) {
                Ok(ready) => {
                    let _ = ready_tx.send(Ok(ready));
                    pump();
                }
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                }
            }
            set_context(None);
        })
        .map_err(|e| Win32Error::new("spawn", &e))?;
    let ready = ready_rx.recv().unwrap_or_else(|_| {
        Err(Win32Error {
            step: "window thread",
            detail: "ended before the window opened".to_owned(),
        })
    });
    match ready {
        Ok(ready) => Ok((thread, ready)),
        Err(error) => {
            let _ = thread.join();
            Err(error)
        }
    }
}

/// The window style: a normal resizable top-level window.
const STYLE: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE = WS_OVERLAPPEDWINDOW;

/// Registers `class` (once per process), creates the window, sizes it to
/// the logical size at its DPI, darkens its title bar and shows it.
fn create(title: &str, class: &str) -> Result<Ready, Win32Error> {
    let title = wide(title);
    let class = wide(class);
    // TEST: win32_window_opens_with_title_and_logical_size
    // SAFETY: no name asks for the module of this executable.
    let module = unsafe { GetModuleHandleW(PCWSTR::null()) }
        .map_err(|e| Win32Error::new("GetModuleHandleW", &e))?;
    let instance = HINSTANCE(module.0);
    // TEST: win32_window_opens_with_title_and_logical_size
    // SAFETY: a system cursor, no instance.
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let window_class = WNDCLASSEXW {
        cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0),
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        hCursor: cursor,
        lpszClassName: PCWSTR(class.as_ptr()),
        ..WNDCLASSEXW::default()
    };
    // TEST: win32_window_opens_with_title_and_logical_size
    // SAFETY: `window_class` and the class name it points to live through
    // the call; Windows copies them.
    if unsafe { RegisterClassExW(&raw const window_class) } == 0 {
        // TEST: win32_window_opens_with_title_and_logical_size
        // SAFETY: reads this thread's last error, right after the call.
        let error = unsafe { GetLastError() };
        if error != ERROR_CLASS_ALREADY_EXISTS {
            return Err(Win32Error {
                step: "RegisterClassExW",
                detail: format!("error {}", error.0),
            });
        }
    }
    // TEST: win32_window_opens_with_title_and_logical_size
    // SAFETY: the class is registered and both strings are NUL-terminated
    // and live through the call; the window procedure finds its context
    // already set on this thread.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            None,
            None,
            Some(instance),
            None,
        )
    }
    .map_err(|e| Win32Error::new("CreateWindowExW", &e))?;
    // TEST: win32_window_opens_with_title_and_logical_size
    // SAFETY: `hwnd` is the window just created on this thread.
    let dpi = match unsafe { GetDpiForWindow(hwnd) } {
        0 => BASE_DPI,
        dpi => dpi,
    };
    with_context(|c| c.dpi.set(dpi));
    let requested = (
        logical_to_physical(LOGICAL_WIDTH, dpi),
        logical_to_physical(LOGICAL_HEIGHT, dpi),
    );
    resize_client(hwnd, requested, dpi);
    let dark = TRUE;
    // TEST: win32_window_uses_the_dark_title_bar
    // SAFETY: `dark` is a BOOL that lives through the call and the size
    // passed is its size.
    let dark = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast::<c_void>(),
            u32::try_from(size_of::<BOOL>()).unwrap_or(4),
        )
    }
    .is_ok();
    // TEST: win32_window_opens_with_title_and_logical_size
    // SAFETY: `hwnd` is this thread's live window; the result is the
    // previous visibility, not an error.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNORMAL) };
    Ok(Ready {
        hwnd: hwnd.0.expose_provenance(),
        dpi,
        requested,
        dark,
    })
}

/// Pumps this thread's messages until `WM_QUIT` or an error.
fn pump() {
    let mut message = MSG::default();
    loop {
        // TEST: win32_drop_joins_the_window_thread
        // SAFETY: `message` is a live, writable MSG; no window filter.
        let got = unsafe { GetMessageW(&raw mut message, None, 0, 0) };
        if got.0 <= 0 {
            return;
        }
        dispatch(&message);
    }
}

/// Translates and dispatches one message of this thread.
fn dispatch(message: &MSG) {
    // TEST: win32_drop_joins_the_window_thread
    // SAFETY: `message` was filled by `GetMessageW` on this thread.
    unsafe {
        let _ = TranslateMessage(message);
        DispatchMessageW(message);
    }
}

/// A nested message loop, as `DefWindowProc` runs while the user drags or
/// resizes the window, until [`WM_APP_MODAL_END`] or `WM_QUIT`.
fn modal_loop() {
    with_context(|c| c.shared.modal.store(true, Ordering::SeqCst));
    let mut message = MSG::default();
    loop {
        // TEST: win32_app_thread_wakes_during_a_modal_loop
        // SAFETY: `message` is a live, writable MSG; no window filter.
        let got = unsafe { GetMessageW(&raw mut message, None, 0, 0) };
        if got.0 == 0 {
            // Hand `WM_QUIT` back to the outer loop.
            // TEST: win32_drop_joins_the_window_thread
            // SAFETY: posts to this thread's own queue.
            unsafe { PostQuitMessage(0) };
            break;
        }
        if got.0 < 0 || message.message == WM_APP_MODAL_END {
            break;
        }
        dispatch(&message);
    }
    with_context(|c| c.shared.modal.store(false, Ordering::SeqCst));
}

/// Makes the client area of `hwnd` `size` physical pixels at `dpi`,
/// keeping its position.
fn resize_client(hwnd: HWND, size: (u32, u32), dpi: u32) {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: i32::try_from(size.0).unwrap_or(i32::MAX),
        bottom: i32::try_from(size.1).unwrap_or(i32::MAX),
    };
    // TEST: win32_resize_reaches_window_metrics
    // SAFETY: `rect` is a live, writable RECT; a failure leaves it as the
    // client size, a slightly small window.
    let _ = unsafe {
        AdjustWindowRectExForDpi(&raw mut rect, STYLE, false, WINDOW_EX_STYLE::default(), dpi)
    };
    // TEST: win32_resize_reaches_window_metrics
    // SAFETY: `hwnd` is this thread's window; the `WM_SIZE` it sends
    // re-enters the window procedure, which only borrows shared.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            rect.right.saturating_sub(rect.left),
            rect.bottom.saturating_sub(rect.top),
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
}

/// Applies a DPI change: the new DPI, the suggested rectangle, and a
/// `Resize` even when the size did not change.
fn change_dpi(hwnd: HWND, dpi: u32, rect: SuggestedRect) {
    let dpi = if dpi == 0 { BASE_DPI } else { dpi };
    with_context(|c| c.dpi.set(dpi));
    // TEST: win32_dpi_change_updates_the_scale
    // SAFETY: `hwnd` is this thread's window; the `WM_SIZE` it sends
    // re-enters the window procedure, which only borrows shared.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            None,
            rect.x,
            rect.y,
            i32::try_from(rect.width).unwrap_or(i32::MAX),
            i32::try_from(rect.height).unwrap_or(i32::MAX),
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
    let (width, height) = client_size_of(hwnd);
    send(FromWindow::Resize { width, height, dpi });
}

/// [`Simulated::DpiChanged`](super::Simulated::DpiChanged): the window's
/// rectangle scaled from the current DPI to `dpi`, as Windows suggests.
fn simulate_dpi(hwnd: HWND, dpi: u32) {
    let old = i64::from(current_dpi().max(1));
    let mut rect = RECT::default();
    // TEST: win32_dpi_change_updates_the_scale
    // SAFETY: `rect` is a live, writable RECT; `hwnd` is this thread's.
    if unsafe { GetWindowRect(hwnd, &raw mut rect) }.is_err() {
        return;
    }
    let scale =
        |span: i32| i32::try_from(i64::from(span) * i64::from(dpi) / old).unwrap_or(i32::MAX);
    let width = scale(rect.right.saturating_sub(rect.left));
    let height = scale(rect.bottom.saturating_sub(rect.top));
    let edges = [
        rect.left,
        rect.top,
        rect.left.saturating_add(width),
        rect.top.saturating_add(height),
    ];
    change_dpi(hwnd, dpi, suggested_rect(edges));
}

/// The window procedure. It never panics: a panic here would abort.
extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_APP_STOP => {
            // TEST: win32_drop_joins_the_window_thread
            // SAFETY: `hwnd` is this thread's window; destroying it sends
            // `WM_DESTROY`, which ends the pump.
            let _ = unsafe { DestroyWindow(hwnd) };
            return LRESULT(0);
        }
        WM_APP_RESIZE => {
            let dpi = current_dpi();
            let width = u32::try_from(wparam.0).unwrap_or(u32::MAX);
            let height = u32::try_from(lparam.0).unwrap_or(0);
            resize_client(
                hwnd,
                (
                    logical_to_physical(width, dpi),
                    logical_to_physical(height, dpi),
                ),
                dpi,
            );
            return LRESULT(0);
        }
        WM_APP_DPI => {
            simulate_dpi(hwnd, u32::try_from(wparam.0).unwrap_or(BASE_DPI));
            return LRESULT(0);
        }
        WM_APP_MODAL => {
            modal_loop();
            return LRESULT(0);
        }
        WM_APP_MODAL_END => return LRESULT(0),
        WM_DESTROY => {
            // TEST: win32_drop_joins_the_window_thread
            // SAFETY: posts `WM_QUIT` to this thread's own queue.
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }
    match decode(message, wparam.0, lparam.0) {
        WindowMessage::Resize { width, height } => {
            send(FromWindow::Resize {
                width,
                height,
                dpi: current_dpi(),
            });
            return LRESULT(0);
        }
        WindowMessage::Minimized => {
            send(FromWindow::Minimized);
            return LRESULT(0);
        }
        WindowMessage::DpiChanged { dpi } => {
            if lparam.0 != 0 {
                let pointer = std::ptr::with_exposed_provenance::<RECT>(lparam.0 as usize);
                // TEST: win32_dpi_change_updates_the_scale
                // SAFETY: `WM_DPICHANGED`'s `lParam` points to a RECT that
                // lives through the message; it is copied out at once.
                let rect = unsafe { pointer.read_unaligned() };
                change_dpi(
                    hwnd,
                    dpi,
                    suggested_rect([rect.left, rect.top, rect.right, rect.bottom]),
                );
            }
            return LRESULT(0);
        }
        WindowMessage::Close => {
            send(FromWindow::Close);
            return LRESULT(0);
        }
        WindowMessage::QueryEndSession => return LRESULT(1),
        WindowMessage::EndSession { ending } => {
            if ending {
                send(FromWindow::Quit);
                if let Some(shared) = with_context(|c| Arc::clone(&c.shared)) {
                    wait_any(&[&shared.flushed], Some(FLUSH_WAIT));
                }
            }
            return LRESULT(0);
        }
        WindowMessage::Other => {}
    }
    // TEST: win32_window_opens_with_title_and_logical_size
    // SAFETY: the parameters are the ones Windows passed for this message.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}
