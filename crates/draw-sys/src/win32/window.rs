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
use std::sync::{Arc, Once, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_CLASS_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, TRUE,
    WPARAM,
};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::Pointer::{
    EnableMouseInPointer, GetPointerInfo, GetPointerPenInfo, GetPointerPenInfoHistory,
    GetPointerType, POINTER_FLAG_INCONTACT, POINTER_INFO, POINTER_PEN_INFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetClientRect, GetForegroundWindow, GetMessageTime, GetMessageW,
    GetWindowRect, IDC_ARROW, LoadCursorW, MSG, PEN_FLAG_BARREL, PM_NOREMOVE, POINTER_INPUT_TYPE,
    PT_PEN, PT_TOUCH, PeekMessageW, PostQuitMessage, RegisterClassExW, SW_SHOWNORMAL,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos, ShowWindow, TranslateMessage,
    WINDOW_EX_STYLE, WM_DESTROY, WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
};
use windows::core::BOOL;
use windows::core::PCWSTR;

use super::decode::{
    BASE_DPI, KeyMessage, KeyboardState, LOGICAL_HEIGHT, LOGICAL_WIDTH, PenSample, PenState,
    PointerState, SuggestedRect, WM_CHAR, WM_KEYDOWN, WM_KEYUP, WM_MOUSEHWHEEL, WM_MOUSEWHEEL,
    WM_POINTERDOWN, WM_POINTERUP, WM_POINTERUPDATE, WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WindowMessage, client_point, decode, logical_to_physical, pointer_buttons, suggested_rect,
    wheel,
};
use super::event::{Event, wait_any};
use super::platform::Win32Error;
use crate::platform::RawEvent;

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
/// Private message: act as if a mouse `WM_POINTERUPDATE` with these
/// parameters arrived; a posted `WM_POINTER*` does not reach the window.
pub(crate) const WM_APP_POINTER: u32 = 0x8000 + 6;

/// How long the window thread waits for the app's flush when the session
/// ends (ADR-T188-1).
const FLUSH_WAIT: Duration = Duration::from_secs(5);

/// What the window thread tells the app thread.
#[derive(Debug, Clone, Copy, PartialEq)]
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
    /// A key, character, pointer or wheel event (T190).
    Input(RawEvent),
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
    /// Held modifiers, `AltGr` and half a surrogate pair (T190).
    keyboard: RefCell<KeyboardState>,
    /// The last mouse point and buttons (T190).
    pointer: RefCell<PointerState>,
    /// The pen contact and barrel seen last (T191).
    pen: RefCell<PenState>,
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
                keyboard: RefCell::new(KeyboardState::default()),
                pointer: RefCell::new(PointerState::default()),
                pen: RefCell::new(PenState::default()),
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

/// `WM_KILLFOCUS`.
const WM_KILLFOCUS: u32 = 0x0008;
/// `WM_POINTERCAPTURECHANGED`: the window lost a pointer's capture.
const WM_POINTERCAPTURECHANGED: u32 = 0x024C;
/// `WM_POINTERWHEEL`: the mouse wheel once `EnableMouseInPointer` is on.
const WM_POINTERWHEEL: u32 = 0x024E;
/// `WM_POINTERHWHEEL`: the tilt wheel once `EnableMouseInPointer` is on.
const WM_POINTERHWHEEL: u32 = 0x024F;
/// `VK_F4`: Alt+F4 still closes the window through `DefWindowProc`.
const VK_F4: usize = 0x73;

/// Sends `event` as input, if there is one.
fn send_input(event: Option<RawEvent>) {
    if let Some(event) = event {
        send(FromWindow::Input(event));
    }
}

/// The key message queued after the current one, without removing it.
fn peek_key(hwnd: HWND) -> Option<KeyMessage> {
    let mut next = MSG::default();
    // TEST: win32_simulated_key_reaches_poll
    // SAFETY: `next` is a live, writable MSG; `hwnd` is this thread's.
    let found = unsafe {
        PeekMessageW(
            &raw mut next,
            Some(hwnd),
            WM_KEYDOWN,
            WM_SYSKEYUP,
            PM_NOREMOVE,
        )
    };
    found.as_bool().then_some(KeyMessage {
        message: next.message,
        wparam: next.wParam.0,
        lparam: next.lParam.0,
        time: next.time,
    })
}

/// The kind of pointer `id`; `None` when the lookup fails, as for a posted
/// simulated message (the mouse).
fn pointer_kind(id: u32) -> Option<POINTER_INPUT_TYPE> {
    let mut kind = POINTER_INPUT_TYPE::default();
    // TEST: win32_simulated_mouse_buttons_and_motion_reach_poll
    // SAFETY: `kind` is a live, writable POINTER_INPUT_TYPE.
    unsafe { GetPointerType(id, &raw mut kind) }
        .is_ok()
        .then_some(kind)
}

/// The `PenSample` of one `POINTER_PEN_INFO`.
fn pen_sample(info: &POINTER_PEN_INFO) -> PenSample {
    let pointer = &info.pointerInfo;
    PenSample {
        x: pointer.ptPixelLocation.x,
        y: pointer.ptPixelLocation.y,
        pressure: info.pressure,
        contact: pointer.pointerFlags.0 & POINTER_FLAG_INCONTACT.0 != 0,
        barrel: info.penFlags & PEN_FLAG_BARREL != 0,
    }
}

/// The pen samples Windows coalesced for pointer `id`, newest first
/// (`GetPointerPenInfoHistory`, else `GetPointerPenInfo`).
fn pen_history(id: u32) -> Vec<PenSample> {
    let mut count = 0u32;
    // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
    // SAFETY: `count` is a live u32; no buffer asks only for the count.
    if unsafe { GetPointerPenInfoHistory(id, &raw mut count, None) }.is_ok() && count > 0 {
        let mut infos = vec![POINTER_PEN_INFO::default(); count as usize];
        // SAFETY: `infos` holds `count` writable entries.
        if unsafe { GetPointerPenInfoHistory(id, &raw mut count, Some(infos.as_mut_ptr())) }.is_ok()
        {
            infos.truncate(count as usize);
            return infos.iter().map(pen_sample).collect();
        }
    }
    let mut info = POINTER_PEN_INFO::default();
    // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
    // SAFETY: `info` is a live, writable POINTER_PEN_INFO.
    if unsafe { GetPointerPenInfo(id, &raw mut info) }.is_ok() {
        vec![pen_sample(&info)]
    } else {
        Vec::new()
    }
}

/// Forgets the pen contact and barrel (capture or focus lost).
fn reset_pen() {
    with_context(|c| {
        if let Ok(mut pen) = c.pen.try_borrow_mut() {
            pen.reset();
        }
    });
}

/// The screen point of the client area's top-left corner.
fn client_origin(hwnd: HWND) -> (i32, i32) {
    let mut origin = POINT::default();
    // TEST: win32_simulated_mouse_buttons_and_motion_reach_poll
    // SAFETY: `origin` is a live, writable POINT; `hwnd` is this thread's.
    let _ = unsafe { ClientToScreen(hwnd, &raw mut origin) };
    (origin.x, origin.y)
}

/// Keys, text, the mouse and the wheel (T190): `Some` result when the
/// message is handled here, `None` when `DefWindowProc` should see it.
fn input(hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> Option<LRESULT> {
    match message {
        WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
            // TEST: win32_simulated_key_reaches_poll
            // SAFETY: reads the current message's time; no parameters.
            let time = unsafe { GetMessageTime() } as u32;
            let key = KeyMessage {
                message,
                wparam,
                lparam,
                time,
            };
            let next = peek_key(hwnd);
            let event = with_context(|c| {
                c.keyboard
                    .try_borrow_mut()
                    .ok()
                    .and_then(|mut keyboard| keyboard.key(&key, next.as_ref()))
            })
            .flatten();
            send_input(event);
            let alt_f4 = (message == WM_SYSKEYDOWN || message == WM_SYSKEYUP) && wparam == VK_F4;
            (!alt_f4).then_some(LRESULT(0))
        }
        WM_CHAR | WM_SYSCHAR => {
            let event = with_context(|c| {
                c.keyboard
                    .try_borrow_mut()
                    .ok()
                    .and_then(|mut keyboard| keyboard.text(wparam, lparam))
            })
            .flatten();
            send_input(event);
            Some(LRESULT(0))
        }
        WM_POINTERUPDATE | WM_POINTERDOWN | WM_POINTERUP => {
            let id = (wparam & 0xFFFF) as u32;
            match pointer_kind(id) {
                Some(kind) if kind == PT_TOUCH => return None,
                Some(kind) if kind == PT_PEN => {
                    let samples = pen_history(id);
                    let origin = client_origin(hwnd);
                    let mut events = Vec::new();
                    with_context(|c| {
                        if let Ok(mut pen) = c.pen.try_borrow_mut() {
                            pen.history(&samples, origin, &mut events);
                        }
                    });
                    trace(format_args!(
                        "pen path: origin {origin:?} samples {samples:?} events {events:?}"
                    ));
                    for event in events {
                        send(FromWindow::Input(event));
                    }
                    return Some(LRESULT(0));
                }
                _ => {}
            }
            let (x, y) = client_point(lparam, client_origin(hwnd));
            let mut events = Vec::new();
            with_context(|c| {
                if let Ok(mut pointer) = c.pointer.try_borrow_mut() {
                    pointer.update(pointer_buttons(wparam), x, y, &mut events);
                }
            });
            for event in events {
                send(FromWindow::Input(event));
            }
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL | WM_POINTERWHEEL => {
            send_input(wheel(WM_MOUSEWHEEL, wparam));
            Some(LRESULT(0))
        }
        WM_MOUSEHWHEEL | WM_POINTERHWHEEL => {
            send_input(wheel(WM_MOUSEHWHEEL, wparam));
            Some(LRESULT(0))
        }
        WM_POINTERCAPTURECHANGED => {
            reset_pen();
            None
        }
        WM_KILLFOCUS => {
            reset_pen();
            with_context(|c| {
                if let Ok(mut keyboard) = c.keyboard.try_borrow_mut() {
                    keyboard.reset();
                }
            });
            None
        }
        _ => None,
    }
}

/// TEMPORARY (T191 diagnosis): one line on stderr, past the test
/// harness's capture, with the milliseconds since the first line.
pub(crate) fn trace(line: std::fmt::Arguments<'_>) {
    use std::io::Write as _;
    static START: OnceLock<Instant> = OnceLock::new();
    let start = *START.get_or_init(Instant::now);
    let _ = writeln!(
        std::io::stderr(),
        "pen-trace {:>9.3} ms {line}",
        start.elapsed().as_secs_f64() * 1000.0
    );
}

/// TEMPORARY (T191 diagnosis): `hwnd` with its class, title, thread and
/// process image, and whether the process is this one.
pub(crate) fn describe_window(hwnd: HWND) -> String {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetWindowTextW, GetWindowThreadProcessId,
    };
    use windows::core::PWSTR;
    if hwnd.0.is_null() {
        return "null".to_owned();
    }
    let mut class = [0u16; 128];
    // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
    // SAFETY: `class` is a live, writable buffer; a stale handle only fails.
    let length = unsafe { GetClassNameW(hwnd, &mut class) };
    let class = String::from_utf16_lossy(&class[..usize::try_from(length).unwrap_or(0)]);
    let mut title = [0u16; 128];
    // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
    // SAFETY: `title` is a live, writable buffer; a stale handle only fails.
    let length = unsafe { GetWindowTextW(hwnd, &mut title) };
    let title = String::from_utf16_lossy(&title[..usize::try_from(length).unwrap_or(0)]);
    let mut pid = 0u32;
    // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
    // SAFETY: `pid` is a live, writable u32.
    let tid = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
    // SAFETY: no parameters.
    let ours = pid == unsafe { GetCurrentProcessId() };
    let mut image = String::new();
    // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
    // SAFETY: plain parameters; the handle is closed below.
    if let Ok(process) = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        let mut buffer = [0u16; 260];
        let mut size = 260u32;
        // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
        // SAFETY: `buffer` holds `size` writable units; `process` is live.
        if unsafe {
            QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &raw mut size,
            )
        }
        .is_ok()
        {
            image = String::from_utf16_lossy(&buffer[..size as usize]);
        }
        // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
        // SAFETY: `process` is open and closed once.
        let _ = unsafe { CloseHandle(process) };
    }
    format!(
        "{:?} [{class}] \"{title}\" pid {pid} tid {tid} ours {ours} {image}",
        hwnd.0
    )
}

/// TEMPORARY (T191 diagnosis): traces activation, focus, capture, mouse,
/// pointer and tablet messages, with what the pointer lookups return.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::format_push_string
)]
fn trace_message(hwnd: HWND, message: u32, wparam: usize, lparam: isize) {
    let traced = matches!(
        message,
        0x0006..=0x0008
            | 0x001C
            | 0x0021
            | 0x0119
            | 0x011A
            | 0x0200..=0x020E
            | 0x0215
            | 0x0238..=0x0251
            | 0x02C0..=0x02DF
    );
    if !traced {
        return;
    }
    let x = (lparam & 0xFFFF) as u16 as i16;
    let y = ((lparam >> 16) & 0xFFFF) as u16 as i16;
    // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
    // SAFETY: no parameters.
    let front = unsafe { GetForegroundWindow() };
    let mut text = format!(
        "msg {message:#06x} hwnd {:?} wparam {wparam:#x} lparam ({x}, {y}) fg {:?}",
        hwnd.0, front.0
    );
    if front != hwnd {
        text += &format!(" fg is {}", describe_window(front));
    }
    match message {
        0x0006 => text += &format!(" | other {}", describe_window(HWND(lparam as *mut c_void))),
        0x0007 | 0x0008 => {
            text += &format!(" | other {}", describe_window(HWND(wparam as *mut c_void)));
        }
        _ => {}
    }
    if (0x0241..=0x0251).contains(&message) {
        let id = (wparam & 0xFFFF) as u32;
        let mut kind = POINTER_INPUT_TYPE::default();
        // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
        // SAFETY: `kind` is a live, writable POINTER_INPUT_TYPE.
        let got = unsafe { GetPointerType(id, &raw mut kind) };
        text += &format!(" | id {id} type {got:?} {}", kind.0);
        let mut info = POINTER_INFO::default();
        // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
        // SAFETY: `info` is a live, writable POINTER_INFO.
        let got = unsafe { GetPointerInfo(id, &raw mut info) };
        text += &format!(
            " | info {got:?} flags {:#x} frame {} src {:?} target {:?} pt ({}, {}) history {}",
            info.pointerFlags.0,
            info.frameId,
            info.sourceDevice.0,
            info.hwndTarget.0,
            info.ptPixelLocation.x,
            info.ptPixelLocation.y,
            info.historyCount
        );
        let mut count = 0u32;
        // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
        // SAFETY: `count` is a live u32; no buffer asks only for the count.
        let got = unsafe { GetPointerPenInfoHistory(id, &raw mut count, None) };
        text += &format!(" | penhistory {got:?} count {count}");
        let mut pen = POINTER_PEN_INFO::default();
        // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
        // SAFETY: `pen` is a live, writable POINTER_PEN_INFO.
        let got = unsafe { GetPointerPenInfo(id, &raw mut pen) };
        text += &format!(
            " | peninfo {got:?} pressure {} flags {:#x} pt ({}, {})",
            pen.pressure,
            pen.pointerInfo.pointerFlags.0,
            pen.pointerInfo.ptPixelLocation.x,
            pen.pointerInfo.ptPixelLocation.y
        );
    }
    trace(format_args!("{text}"));
}

/// The window procedure. It never panics: a panic here would abort.
extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    trace_message(hwnd, message, wparam.0, lparam.0);
    if let Some(result) = input(hwnd, message, wparam.0, lparam.0) {
        return result;
    }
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
        WM_APP_POINTER => {
            let _ = input(hwnd, WM_POINTERUPDATE, wparam.0, lparam.0);
            return LRESULT(0);
        }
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
