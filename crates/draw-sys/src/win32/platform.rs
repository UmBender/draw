//! `Win32Platform`: the app thread's side of the window thread
//! (ADR-T187-4). Only the window part of `Platform` is in; input comes with
//! T190 and T191.

#![allow(unsafe_code)]

use std::fmt;
use std::future::{Future, ready};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use std::ffi::c_void;

use windows::Win32::Foundation::{
    CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, LPARAM, POINT, WPARAM,
};
use windows::Win32::Foundation::{GlobalFree, HGLOBAL, HWND};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Threading::{GetCurrentProcess, WaitForSingleObject};
use windows::Win32::UI::Controls::{
    CreateSyntheticPointerDevice, DestroySyntheticPointerDevice, HSYNTHETICPOINTERDEVICE,
    POINTER_DEVICE_INFO, POINTER_DEVICE_TYPE_EXTERNAL_PEN, POINTER_DEVICE_TYPE_INTEGRATED_PEN,
    POINTER_FEEDBACK_NONE, POINTER_TYPE_INFO, POINTER_TYPE_INFO_0,
};
use windows::Win32::UI::Input::Pointer::{
    GetPointerDevices, InjectSyntheticPointerInput, POINTER_FLAG_DOWN, POINTER_FLAG_INCONTACT,
    POINTER_FLAG_INRANGE, POINTER_FLAG_UP, POINTER_FLAG_UPDATE, POINTER_FLAGS, POINTER_INFO,
    POINTER_PEN_INFO,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_MESSAGE, PEN_MASK_PRESSURE, PT_PEN, WINDOW_EX_STYLE,
    WINDOW_STYLE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    HWND_TOPMOST, IsWindow, PostMessageW, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow,
    SetWindowPos, WindowFromPoint,
};
use windows::core::{BOOL, PCSTR, PCWSTR, s, w};

use super::decode::{
    CLIPBOARD_ATTEMPTS, CLIPBOARD_RETRY_MS, WM_CHAR, WM_CLOSE, WM_ENDSESSION, WM_KEYDOWN, WM_KEYUP,
    WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_QUERYENDSESSION, dibv5_from_rgba, pen_device_name,
    window_metrics,
};
use super::event::wait_any;
use super::window::{
    self, FromWindow, Shared, WM_APP_DPI, WM_APP_MODAL, WM_APP_MODAL_END, WM_APP_POINTER,
    WM_APP_RESIZE, WM_APP_STOP, client_size_of, hwnd_from,
};
use crate::platform::{CloseState, Platform, RawEvent, WindowMetrics};

/// The longest `next_frame` waits for an event while there is no swap
/// chain to pace it.
const FRAME_WAIT: Duration = Duration::from_millis(16);

/// How long the foreground must stay unchanged before a new synthetic pen
/// takes it, and how long the window must then keep it (T191).
const FOREGROUND_SETTLE: Duration = Duration::from_millis(150);

/// The longest a new synthetic pen waits for the foreground (T191).
const FOREGROUND_PATIENCE: Duration = Duration::from_secs(3);

/// How often the foreground is looked at while it settles.
const FOREGROUND_POLL: Duration = Duration::from_millis(5);

/// The longest `next_frame` waits on the swap chain's frame-latency
/// object (ADR-T189-1).
const LATENCY_WAIT: Duration = Duration::from_secs(1);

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
    /// `WM_KEYDOWN`/`WM_KEYUP` of virtual key `vk`.
    Key {
        /// The virtual key.
        vk: u16,
        /// Pressed (`true`) or released.
        down: bool,
    },
    /// `WM_CHAR` of one UTF-16 unit.
    Char(u16),
    /// A mouse `WM_POINTERUPDATE` at client pixel `(x, y)` with `buttons`
    /// held (bits as [`pointer_buttons`](super::decode::pointer_buttons)).
    Pointer {
        /// Client x in physical pixels.
        x: i32,
        /// Client y in physical pixels.
        y: i32,
        /// Held buttons, bit 0 the first.
        buttons: u8,
    },
    /// `WM_MOUSEWHEEL` (or `WM_MOUSEHWHEEL` when `horizontal`) of `delta`
    /// wheel units.
    Wheel {
        /// Wheel units, 120 per notch.
        delta: i16,
        /// Tilt instead of the vertical wheel.
        horizontal: bool,
    },
    /// One frame of a synthetic pen (`InjectSyntheticPointerInput`) at
    /// client pixel `(x, y)`.
    Pen {
        /// Client x in physical pixels.
        x: i32,
        /// Client y in physical pixels.
        y: i32,
        /// Raw pressure, `0..=1024`.
        pressure: u32,
        /// The pen touches the surface.
        contact: bool,
    },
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
    closing: CloseState,
    minimized: bool,
    update_scheduled: bool,
    /// The limit of the next idle wait (T275).
    wake: Option<Duration>,
    /// The platform's own duplicate of the swap chain's frame-latency
    /// waitable object, as its raw `HANDLE` value; closed on drop
    /// (ADR-T189-1).
    latency: Option<usize>,
    /// The synthetic pen of [`Simulated::Pen`] as its raw handle, 0 until
    /// the first frame; destroyed on drop.
    pen: AtomicUsize,
    /// The synthetic pen touched the surface at the last frame.
    pen_contact: AtomicBool,
}

/// A procedure address as `GetProcAddress` returns it.
// TEST: windows_preflight_passes_on_the_ci_runner
pub(super) type RawProc = unsafe extern "system" fn() -> isize;

/// `RTL_OSVERSIONINFOW`.
#[repr(C)]
struct OsVersionInfo {
    size: u32,
    major: u32,
    minor: u32,
    build: u32,
    platform: u32,
    service_pack: [u16; 128],
}

/// The address of `name` in the already loaded system `module` (kernel32,
/// ntdll), or `None`.
pub(super) fn system_proc(module: PCWSTR, name: PCSTR) -> Option<RawProc> {
    // TEST: windows_preflight_passes_on_the_ci_runner
    // SAFETY: `module` is a static wide string; the handle is not freed.
    let handle = unsafe { GetModuleHandleW(module) }.ok()?;
    // SAFETY: `handle` is a loaded module and `name` a static C string.
    unsafe { GetProcAddress(handle, name) }
}

impl Win32Platform {
    /// Attaches the process to its parent's console
    /// (`AttachConsole(ATTACH_PARENT_PROCESS)`, T192), so the command-line
    /// modes of a `windows`-subsystem program can print. `false` when there
    /// is no parent console (started from Explorer).
    #[must_use]
    pub fn attach_parent_console() -> bool {
        /// `ATTACH_PARENT_PROCESS`: `(DWORD)-1`.
        const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
        // TEST: draw_exe_prints_the_version_in_a_console
        type AttachConsole = unsafe extern "system" fn(u32) -> i32;
        let Some(proc) = system_proc(w!("kernel32.dll"), s!("AttachConsole")) else {
            return false;
        };
        // SAFETY: `AttachConsole` has this signature (BOOL WINAPI
        // AttachConsole(DWORD)); the pointer comes from kernel32.
        let attach = unsafe { std::mem::transmute::<RawProc, AttachConsole>(proc) };
        // TEST: draw_exe_prints_the_version_in_a_console
        // SAFETY: plain call with a constant argument.
        unsafe { attach(ATTACH_PARENT_PROCESS) != 0 }
    }

    /// Restricts DLL loading to System32
    /// (`SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`, T192);
    /// the first call of the Windows `main`. `false` when it fails.
    #[must_use]
    pub fn restrict_dll_search() -> bool {
        /// `LOAD_LIBRARY_SEARCH_SYSTEM32`.
        const SEARCH_SYSTEM32: u32 = 0x0000_0800;
        // TEST: draw_exe_prints_the_version_in_a_console
        type SetDefaultDllDirectories = unsafe extern "system" fn(u32) -> i32;
        let Some(proc) = system_proc(w!("kernel32.dll"), s!("SetDefaultDllDirectories")) else {
            return false;
        };
        // SAFETY: `SetDefaultDllDirectories` has this signature (BOOL WINAPI
        // SetDefaultDllDirectories(DWORD)); the pointer comes from kernel32.
        let set = unsafe { std::mem::transmute::<RawProc, SetDefaultDllDirectories>(proc) };
        // TEST: draw_exe_prints_the_version_in_a_console
        // SAFETY: plain call with a constant, documented flag.
        unsafe { set(SEARCH_SYSTEM32) != 0 }
    }

    /// The real Windows version as `(major, minor, build)`
    /// (`RtlGetVersion`, T192), not the manifest's view.
    #[must_use]
    pub fn os_version() -> (u32, u32, u32) {
        // TEST: windows_preflight_passes_on_the_ci_runner
        type RtlGetVersion = unsafe extern "system" fn(*mut OsVersionInfo) -> i32;
        let Some(proc) = system_proc(w!("ntdll.dll"), s!("RtlGetVersion")) else {
            return (0, 0, 0);
        };
        // SAFETY: `RtlGetVersion` has this signature (NTSTATUS
        // RtlGetVersion(PRTL_OSVERSIONINFOW)); the pointer comes from ntdll.
        let get = unsafe { std::mem::transmute::<RawProc, RtlGetVersion>(proc) };
        let mut info = OsVersionInfo {
            size: u32::try_from(std::mem::size_of::<OsVersionInfo>()).unwrap_or(u32::MAX),
            major: 0,
            minor: 0,
            build: 0,
            platform: 0,
            service_pack: [0; 128],
        };
        // TEST: windows_preflight_passes_on_the_ci_runner
        // SAFETY: `info` is a valid, writable `RTL_OSVERSIONINFOW` with its
        // size set, alive for the call.
        let status = unsafe { get(&raw mut info) };
        if status < 0 {
            return (0, 0, 0);
        }
        (info.major, info.minor, info.build)
    }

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
            closing: CloseState::Open,
            minimized: false,
            update_scheduled: false,
            wake: None,
            latency: None,
            pen: AtomicUsize::new(0),
            pen_contact: AtomicBool::new(false),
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
        let own = match handle {
            Some(raw) => Some(duplicate(raw)?),
            None => None,
        };
        if let Some(old) = std::mem::replace(&mut self.latency, own) {
            close(old);
        }
        Ok(())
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
        self.closing != CloseState::Open
    }

    /// Whether the session ends: flush, then drop the platform within 5
    /// seconds (ADR-T188-1).
    #[must_use]
    pub fn session_ending(&self) -> bool {
        self.closing == CloseState::SessionEnding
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
            Simulated::EnterModalLoop => self.post(WM_APP_MODAL, 0, 0),
            Simulated::LeaveModalLoop => self.post(WM_APP_MODAL_END, 0, 0),
            Simulated::Pen {
                x,
                y,
                pressure,
                contact,
            } => {
                self.inject_pen(POINT { x, y }, pressure, contact);
            }
            other @ (Simulated::Close
            | Simulated::EndSession
            | Simulated::DpiChanged(_)
            | Simulated::Key { .. }
            | Simulated::Char(_)
            | Simulated::Pointer { .. }
            | Simulated::Wheel { .. }) => {
                for (message, wparam, lparam) in posted_messages(self.hwnd, other) {
                    self.post(message, wparam, lparam);
                }
            }
        }
    }

    /// The names of the `PT_PEN` devices of `GetPointerDevices`; empty on
    /// failure.
    #[must_use]
    pub fn pen_devices() -> Vec<String> {
        let mut count = 0u32;
        // TEST: win32_synthetic_pen_device_is_listed
        // SAFETY: `count` is a live u32; no buffer asks only for the count.
        if unsafe { GetPointerDevices(&raw mut count, None) }.is_err() || count == 0 {
            return Vec::new();
        }
        // SAFETY: POINTER_DEVICE_INFO is plain data; all zeros is valid.
        let zero: POINTER_DEVICE_INFO = unsafe { std::mem::zeroed() };
        let mut devices = vec![zero; count as usize];
        // TEST: win32_synthetic_pen_device_is_listed
        // SAFETY: `devices` holds `count` writable entries.
        if unsafe { GetPointerDevices(&raw mut count, Some(devices.as_mut_ptr())) }.is_err() {
            return Vec::new();
        }
        devices.truncate(count as usize);
        devices
            .iter()
            .filter(|d| {
                d.pointerDeviceType == POINTER_DEVICE_TYPE_INTEGRATED_PEN
                    || d.pointerDeviceType == POINTER_DEVICE_TYPE_EXTERNAL_PEN
            })
            .map(|d| pen_device_name(&d.productString))
            .collect()
    }

    /// Makes the window the foreground window once the foreground has
    /// stopped changing, and waits until it has kept it for
    /// [`FOREGROUND_SETTLE`]; `false` after [`FOREGROUND_PATIENCE`].
    ///
    /// Synthetic pen frames injected while another process takes the
    /// foreground never reach the window (T191 log): closing the previous
    /// window hands the foreground to the window behind it, and that
    /// process finishes taking it some milliseconds later, possibly after
    /// this window came to the front.
    fn settle_foreground(&self) -> bool {
        let ours = hwnd_from(self.hwnd);
        let deadline = Instant::now() + FOREGROUND_PATIENCE;
        let mut seen = None;
        let mut since = Instant::now();
        while Instant::now() < deadline {
            // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
            // SAFETY: no parameters.
            let front = unsafe { GetForegroundWindow() };
            if seen != Some(front) {
                seen = Some(front);
                since = Instant::now();
            } else if since.elapsed() >= FOREGROUND_SETTLE {
                if front == ours {
                    return true;
                }
                // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
                // SAFETY: a stale handle only fails.
                let _ = unsafe { SetForegroundWindow(ours) };
                since = Instant::now();
            }
            thread::sleep(FOREGROUND_POLL);
        }
        false
    }

    /// Injects one synthetic pen frame at client `point`.
    fn inject_pen(&self, mut point: POINT, pressure: u32, contact: bool) {
        let mut raw = self.pen.load(Ordering::Relaxed);
        if raw == 0 {
            // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
            // SAFETY: plain parameters; the handle is destroyed on drop.
            let Ok(device) =
                (unsafe { CreateSyntheticPointerDevice(PT_PEN, 1, POINTER_FEEDBACK_NONE) })
            else {
                eprintln!("synthetic pen: CreateSyntheticPointerDevice failed");
                return;
            };
            raw = device.0.expose_provenance();
            self.pen.store(raw, Ordering::Relaxed);
            // A frame goes to the window under its point, and a window
            // that is not the process's first may open behind another.
            // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
            // SAFETY: only the z-order of this platform's window changes.
            let _ = unsafe {
                SetWindowPos(
                    hwnd_from(self.hwnd),
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE,
                )
            };
            if !self.settle_foreground() {
                eprintln!("synthetic pen: the window did not keep the foreground");
            }
        }
        // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
        // SAFETY: `point` is a live, writable POINT; a stale handle only fails.
        let _ = unsafe { ClientToScreen(hwnd_from(self.hwnd), &raw mut point) };
        let was = self.pen_contact.swap(contact, Ordering::Relaxed);
        let flags = match (was, contact) {
            (false, true) => POINTER_FLAG_DOWN | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT,
            (true, true) => POINTER_FLAG_UPDATE | POINTER_FLAG_INRANGE | POINTER_FLAG_INCONTACT,
            (true, false) => POINTER_FLAG_UP | POINTER_FLAG_INRANGE,
            (false, false) => POINTER_FLAG_UPDATE | POINTER_FLAG_INRANGE,
        };
        let info = POINTER_TYPE_INFO {
            r#type: PT_PEN,
            Anonymous: POINTER_TYPE_INFO_0 {
                penInfo: POINTER_PEN_INFO {
                    pointerInfo: POINTER_INFO {
                        pointerType: PT_PEN,
                        pointerFlags: POINTER_FLAGS(flags.0),
                        ptPixelLocation: point,
                        ..Default::default()
                    },
                    penMask: PEN_MASK_PRESSURE,
                    pressure,
                    ..Default::default()
                },
            },
        };
        // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
        // SAFETY: `raw` is the live device; `info` is one initialised frame.
        let injected = unsafe { InjectSyntheticPointerInput(pen_from(raw), &[info]) };
        // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
        // SAFETY: `point` is a plain screen point.
        let under = unsafe { WindowFromPoint(point) };
        // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
        // SAFETY: no parameters.
        let front = unsafe { GetForegroundWindow() };
        let ours = hwnd_from(self.hwnd);
        if injected.is_err() || under != ours || front != ours {
            let mut class = [0u16; 128];
            // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
            // SAFETY: `class` is a live, writable buffer.
            let length = unsafe { GetClassNameW(under, &mut class) };
            let class = String::from_utf16_lossy(&class[..usize::try_from(length).unwrap_or(0)]);
            eprintln!(
                "synthetic pen at ({}, {}): {injected:?}, window under it {under:?} ({class}), \
                 foreground {front:?}, ours {:?}",
                point.x,
                point.y,
                hwnd_from(self.hwnd)
            );
        }
    }

    /// The `CF_UNICODETEXT` text of the clipboard, `None` when absent.
    ///
    /// # Errors
    ///
    /// The clipboard stays busy or the text cannot be read.
    pub fn try_clipboard_text(&self) -> Result<Option<String>, Win32Error> {
        let _open = open_clipboard(Some(hwnd_from(self.hwnd)))?;
        Ok(clipboard_bytes(CF_UNICODETEXT).map(|bytes| {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_le_bytes(pair))
                .take_while(|&u| u != 0)
                .collect();
            String::from_utf16_lossy(&units)
        }))
    }

    /// Puts `text` on the clipboard as `CF_UNICODETEXT`.
    ///
    /// # Errors
    ///
    /// The clipboard stays busy or the text cannot be stored.
    pub fn try_set_clipboard_text(&self, text: &str) -> Result<(), Win32Error> {
        let bytes: Vec<u8> = text
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        let _open = open_clipboard(Some(hwnd_from(self.hwnd)))?;
        empty_clipboard()?;
        put_clipboard(CF_UNICODETEXT, &bytes)
    }

    /// Puts `png` on the clipboard as the registered `"PNG"` format and,
    /// when WIC decodes it, as `CF_DIBV5`.
    ///
    /// # Errors
    ///
    /// The clipboard stays busy or the bytes cannot be stored.
    pub fn try_set_clipboard_png(&self, png: &[u8]) -> Result<(), Win32Error> {
        let dib = decode_png(png).and_then(|(w, h, rgba)| dibv5_from_rgba(w, h, &rgba));
        let _open = open_clipboard(Some(hwnd_from(self.hwnd)))?;
        empty_clipboard()?;
        put_clipboard(png_format(), png)?;
        match dib {
            Some(dib) => put_clipboard(CF_DIBV5, &dib),
            None => Ok(()),
        }
    }

    /// The raw bytes of the clipboard's `"PNG"` format, if any.
    #[must_use]
    pub fn clipboard_png(&self) -> Option<Vec<u8>> {
        let _open = open_clipboard(Some(hwnd_from(self.hwnd))).ok()?;
        let mut bytes = clipboard_bytes(png_format())?;
        // GlobalSize may round up: keep up to the IEND chunk's CRC.
        if let Some(end) = bytes.windows(4).rposition(|w| w == b"IEND") {
            bytes.truncate((end + 8).min(bytes.len()));
        }
        Some(bytes)
    }

    /// The raw bytes of the clipboard's `CF_DIBV5` format, if any.
    #[must_use]
    pub fn clipboard_dibv5(&self) -> Option<Vec<u8>> {
        let _open = open_clipboard(Some(hwnd_from(self.hwnd))).ok()?;
        let mut bytes = clipboard_bytes(CF_DIBV5)?;
        // GlobalSize may round up: keep the header and `bV5SizeImage`.
        let image = bytes
            .get(20..24)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
        if let Some(image) = image {
            bytes.truncate((124 + image as usize).min(bytes.len()));
        }
        Some(bytes)
    }

    /// Test hook playing "another program": a new thread opens the
    /// clipboard, this returns once it is open, and the thread closes it
    /// after `hold`.
    ///
    /// # Errors
    ///
    /// The thread cannot open the clipboard.
    pub fn hold_clipboard(&self, hold: Duration) -> Result<JoinHandle<()>, Win32Error> {
        let (opened, wait) = mpsc::channel::<Result<(), String>>();
        let thread = std::thread::spawn(move || {
            // TEST: win32_busy_clipboard_is_retried_then_reported
            // SAFETY: a message-only STATIC window owned by this thread.
            let window = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    w!("draw clipboard holder"),
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    Some(HWND_MESSAGE),
                    None,
                    None,
                    None,
                )
            };
            let window = match window {
                Ok(window) => window,
                Err(e) => {
                    let _ = opened.send(Err(e.to_string()));
                    return;
                }
            };
            match open_clipboard(Some(window)) {
                Ok(open) => {
                    let _ = opened.send(Ok(()));
                    std::thread::sleep(hold);
                    drop(open);
                }
                Err(e) => {
                    let _ = opened.send(Err(e.to_string()));
                }
            }
            // TEST: win32_busy_clipboard_is_retried_then_reported
            // SAFETY: `window` is this thread's own window.
            let _ = unsafe { DestroyWindow(window) };
        });
        match wait.recv() {
            Ok(Ok(())) => Ok(thread),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(Win32Error::new("hold_clipboard", &e))
            }
            Err(e) => Err(Win32Error::new("hold_clipboard", &e)),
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
        if let Some(latency) = self.latency.take() {
            close(latency);
        }
        let pen = self.pen.swap(0, Ordering::Relaxed);
        if pen != 0 {
            // TEST: win32_synthetic_pen_stroke_reports_pressure_and_history
            // SAFETY: `pen` came from CreateSyntheticPointerDevice and is
            // destroyed once (swapped to 0).
            unsafe { DestroySyntheticPointerDevice(pen_from(pen)) };
        }
    }
}

/// `CF_UNICODETEXT`.
const CF_UNICODETEXT: u32 = 13;
/// `CF_DIBV5`.
const CF_DIBV5: u32 = 17;

/// The synthetic pointer device of the raw value `raw`.
fn pen_from(raw: usize) -> HSYNTHETICPOINTERDEVICE {
    HSYNTHETICPOINTERDEVICE(std::ptr::with_exposed_provenance_mut::<c_void>(raw))
}

/// The open clipboard; closed on drop.
struct OpenedClipboard;

impl Drop for OpenedClipboard {
    fn drop(&mut self) {
        // TEST: win32_clipboard_text_round_trip
        // SAFETY: this thread opened the clipboard.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Opens the clipboard for `owner`, tried `CLIPBOARD_ATTEMPTS` times
/// `CLIPBOARD_RETRY_MS` apart.
fn open_clipboard(owner: Option<HWND>) -> Result<OpenedClipboard, Win32Error> {
    let mut last = String::new();
    for attempt in 0..CLIPBOARD_ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(CLIPBOARD_RETRY_MS));
        }
        // TEST: win32_busy_clipboard_is_retried_then_reported
        // SAFETY: plain parameter; closed by `OpenedClipboard`.
        match unsafe { OpenClipboard(owner) } {
            Ok(()) => return Ok(OpenedClipboard),
            Err(e) => last = e.to_string(),
        }
    }
    Err(Win32Error::new("OpenClipboard", &last))
}

/// Empties the open clipboard.
fn empty_clipboard() -> Result<(), Win32Error> {
    // TEST: win32_clipboard_text_round_trip
    // SAFETY: the clipboard is open on this thread.
    unsafe { EmptyClipboard() }.map_err(|e| Win32Error::new("EmptyClipboard", &e))
}

/// The registered `"PNG"` clipboard format.
fn png_format() -> u32 {
    // TEST: win32_clipboard_image_is_png_and_dib
    // SAFETY: a static NUL-terminated name.
    unsafe { RegisterClipboardFormatW(w!("PNG")) }
}

/// The bytes of `format` on the open clipboard, if any.
fn clipboard_bytes(format: u32) -> Option<Vec<u8>> {
    // TEST: win32_clipboard_text_round_trip
    // SAFETY: the clipboard is open; the handle stays owned by it.
    let handle = unsafe { GetClipboardData(format) }.ok()?;
    let global = HGLOBAL(handle.0);
    // SAFETY: `global` is the clipboard's memory, locked while read.
    unsafe {
        let size = GlobalSize(global);
        let data = GlobalLock(global);
        if data.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(data.cast::<u8>(), size).to_vec();
        let _ = GlobalUnlock(global);
        Some(bytes)
    }
}

/// Puts `bytes` as `format` on the open, emptied clipboard.
fn put_clipboard(format: u32, bytes: &[u8]) -> Result<(), Win32Error> {
    // TEST: win32_clipboard_text_round_trip
    // SAFETY: a fresh movable block of `bytes.len()` bytes, filled while
    // locked; the clipboard owns it once set, else it is freed here.
    unsafe {
        let global = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))
            .map_err(|e| Win32Error::new("GlobalAlloc", &e))?;
        let data = GlobalLock(global);
        if data.is_null() {
            let _ = GlobalFree(Some(global));
            return Err(Win32Error::new("GlobalLock", &"null"));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(global);
        if let Err(e) = SetClipboardData(format, Some(HANDLE(global.0))) {
            let _ = GlobalFree(Some(global));
            return Err(Win32Error::new("SetClipboardData", &e));
        }
    }
    Ok(())
}

/// `png` decoded by WIC as `(width, height, RGBA)`; `None` when WIC cannot.
fn decode_png(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    // TEST: win32_clipboard_image_is_png_and_dib
    // SAFETY: COM is initialised for this call and released after.
    let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let decoded = wic_decode(png);
    if init.is_ok() {
        // SAFETY: balances the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
    decoded
}

/// [`decode_png`] once COM is initialised.
fn wic_decode(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    // TEST: win32_clipboard_image_is_png_and_dib
    // SAFETY: WIC calls with live interfaces and a buffer of the stride
    // times the height.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = SHCreateMemStream(Some(png))?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let (mut width, mut height) = (0u32, 0u32);
        converter.GetSize(&raw mut width, &raw mut height).ok()?;
        let stride = width.checked_mul(4)?;
        let mut rgba = vec![0u8; (stride as usize).checked_mul(height as usize)?];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut rgba)
            .ok()?;
        Some((width, height, rgba))
    }
}

/// The handle of the raw value `raw`.
fn handle_from(raw: usize) -> HANDLE {
    HANDLE(std::ptr::with_exposed_provenance_mut::<c_void>(raw))
}

/// A duplicate of the handle `raw`, owned by the caller.
fn duplicate(raw: usize) -> Result<usize, Win32Error> {
    let mut own = HANDLE::default();
    // TEST: d3d11_frame_latency_wait_paces_frames
    // SAFETY: both process handles are the current-process pseudo handle;
    // `raw` is a handle the caller holds open for the call; `own` is a
    // live local the call writes once.
    unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle_from(raw),
            GetCurrentProcess(),
            &raw mut own,
            0,
            false,
            DUPLICATE_SAME_ACCESS,
        )
    }
    .map_err(|e| Win32Error::new("DuplicateHandle", &e))?;
    Ok(own.0.expose_provenance())
}

/// Closes a handle made by [`duplicate`].
fn close(raw: usize) {
    // TEST: d3d11_frame_latency_wait_paces_frames
    // SAFETY: `raw` came from `duplicate`, is owned by the platform and is
    // closed exactly once.
    let _ = unsafe { CloseHandle(handle_from(raw)) };
}

/// Waits until the frame-latency object `raw` is signalled or `timeout`
/// passes.
fn wait_latency(raw: usize, timeout: Duration) {
    let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
    // TEST: d3d11_frame_latency_wait_paces_frames
    // SAFETY: `raw` is the platform's own open duplicate of a waitable
    // object; the wait only reads it.
    let _ = unsafe { WaitForSingleObject(handle_from(raw), millis) };
}

/// Whether `handle` (from [`Win32Platform::handle`]) is still a window.
#[must_use]
pub fn is_window(handle: usize) -> bool {
    // TEST: win32_drop_joins_the_window_thread
    // SAFETY: `IsWindow` accepts any value and only reads.
    unsafe { IsWindow(Some(hwnd_from(handle))) }.as_bool()
}

/// The top-level window of process `pid` whose class is `class`, as a
/// handle for [`send_simulated`] and [`is_window`].
#[must_use]
pub fn process_window(pid: u32, class: &str) -> Option<usize> {
    /// What the enumeration looks for, and what it found.
    struct Search {
        pid: u32,
        class: Vec<u16>,
        found: Option<usize>,
    }

    // TEST: end_session_flushes_the_autosave
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: `lparam` is the `Search` that `process_window` keeps
        // alive and borrows only through this pointer during `EnumWindows`.
        let search = unsafe { &mut *(lparam.0 as *mut Search) };
        let mut pid = 0u32;
        // SAFETY: `pid` is a live, writable u32; `hwnd` comes from Windows.
        let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
        if pid != search.pid {
            return BOOL(1);
        }
        let mut buffer = [0u16; 256];
        // TEST: end_session_flushes_the_autosave
        // SAFETY: `buffer` is a live, writable slice.
        let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
        let name = buffer
            .get(..usize::try_from(length).unwrap_or(0))
            .unwrap_or(&[]);
        if name == search.class.as_slice() {
            search.found = Some(hwnd.0 as usize);
            return BOOL(0);
        }
        BOOL(1)
    }

    let mut search = Search {
        pid,
        class: class.encode_utf16().collect(),
        found: None,
    };
    // TEST: draw_exe_opens_and_closes_cleanly
    // SAFETY: `visit` only runs during the call, while `search` lives; an
    // early stop only makes the call report an error, which is ignored.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM((&raw mut search) as isize)) };
    search.found
}

/// The messages that stand for `message` on window `hwnd`; empty for the
/// ones that are not plain posts (`Pen`, the modal loop).
fn posted_messages(hwnd: usize, message: Simulated) -> Vec<(u32, usize, isize)> {
    match message {
        Simulated::Close => vec![(WM_CLOSE, 0, 0)],
        Simulated::EndSession => vec![(WM_QUERYENDSESSION, 0, 0), (WM_ENDSESSION, 1, 0)],
        Simulated::DpiChanged(dpi) => vec![(WM_APP_DPI, dpi as usize, 0)],
        Simulated::Key { vk, down } => {
            // Repeat count 1; a key up also has the previous-state and
            // transition bits (30 and 31), as Windows sets them.
            let (message, lparam) = if down {
                (WM_KEYDOWN, 1)
            } else {
                (WM_KEYUP, 1 | (0b11 << 30))
            };
            vec![(message, usize::from(vk), lparam)]
        }
        Simulated::Char(unit) => vec![(WM_CHAR, usize::from(unit), 1)],
        Simulated::Pointer { x, y, buttons } => {
            let mut point = POINT { x, y };
            // TEST: win32_simulated_mouse_buttons_and_motion_reach_poll
            // SAFETY: `point` is a live, writable POINT; a stale handle
            // only fails.
            let _ = unsafe { ClientToScreen(hwnd_from(hwnd), &raw mut point) };
            let flags = (usize::from(buttons) & 0x1F) << 4;
            let low = |v: i32| usize::from(v as u16).cast_signed();
            vec![(
                WM_APP_POINTER,
                flags << 16,
                low(point.x) | (low(point.y) << 16),
            )]
        }
        Simulated::Wheel { delta, horizontal } => {
            let message = if horizontal {
                WM_MOUSEHWHEEL
            } else {
                WM_MOUSEWHEEL
            };
            vec![(message, usize::from(delta as u16) << 16, 0)]
        }
        Simulated::Pen { .. } | Simulated::EnterModalLoop | Simulated::LeaveModalLoop => Vec::new(),
    }
}

/// Sends `message` to another process's window `handle`, as
/// [`Win32Platform::simulate`] does to its own. `false` when the message
/// cannot cross processes (`Pen`, the modal loop) or the send fails.
#[must_use]
pub fn send_simulated(handle: usize, message: Simulated) -> bool {
    let posts = posted_messages(handle, message);
    !posts.is_empty()
        && posts.into_iter().all(|(message, wparam, lparam)| {
            // TEST: draw_exe_opens_and_closes_cleanly
            // SAFETY: posting copies the plain parameters into the window
            // thread's queue; a stale handle only fails.
            unsafe {
                PostMessageW(
                    Some(hwnd_from(handle)),
                    message,
                    WPARAM(wparam),
                    LPARAM(lparam),
                )
            }
            .is_ok()
        })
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
                    if self.closing == CloseState::Open {
                        self.closing = CloseState::Requested;
                    }
                }
                FromWindow::Quit => self.closing = CloseState::SessionEnding,
                FromWindow::Input(event) => out.push(event),
            }
        }
    }

    fn window(&mut self) -> WindowMetrics {
        window_metrics(self.size.0, self.size.1, self.dpi)
    }

    fn clipboard_text(&mut self) -> Option<String> {
        self.try_clipboard_text().unwrap_or_else(|e| {
            eprintln!("draw: clipboard: {e}");
            None
        })
    }

    fn set_clipboard_text(&mut self, text: &str) {
        if let Err(e) = self.try_set_clipboard_text(text) {
            eprintln!("draw: clipboard: {e}");
        }
    }

    fn set_clipboard_png(&mut self, png: &[u8]) {
        if let Err(e) = self.try_set_clipboard_png(png) {
            eprintln!("draw: clipboard: {e}");
        }
    }

    fn schedule_update(&mut self) {
        self.update_scheduled = true;
    }

    fn paused(&self) -> bool {
        self.minimized
    }

    fn close_state(&self) -> CloseState {
        self.closing
    }

    fn pace_frames(&mut self, handle: Option<usize>) {
        if let Err(e) = self.set_frame_latency_handle(handle) {
            eprintln!("draw: frame latency: {e}");
            // Back to the timer: nothing signals the old handle any more.
            let _ = self.set_frame_latency_handle(None);
        }
    }

    fn next_frame(&mut self) -> impl Future<Output = ()> {
        if let Some(latency) = self.latency {
            // Paced by the swap chain: at most one frame queued.
            self.update_scheduled = false;
            wait_latency(latency, LATENCY_WAIT);
        } else if !std::mem::take(&mut self.update_scheduled) && !self.close_requested() {
            wait_any(&[&self.shared.wake], Some(FRAME_WAIT));
        }
        ready(())
    }

    fn wake_within(&mut self, wait: Option<Duration>) {
        self.wake = wait;
    }

    fn next_idle(&mut self) -> impl Future<Output = ()> {
        let wait = self.wake.take();
        if !std::mem::take(&mut self.update_scheduled) && !self.close_requested() {
            wait_any(&[&self.shared.wake], wait);
        }
        ready(())
    }
}
