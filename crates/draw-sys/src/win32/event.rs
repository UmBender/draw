//! An auto-reset Win32 event behind a safe type: the window thread sets
//! it, the app thread waits on it (ADR-T187-4).

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects,
};
use windows::core::PCWSTR;

/// An auto-reset event, kept as its raw handle value so that it is `Send`
/// and `Sync`; closed on drop.
#[derive(Debug)]
pub(crate) struct Event {
    raw: usize,
}

impl Event {
    /// A new auto-reset event, not set.
    pub(crate) fn new() -> windows::core::Result<Self> {
        // TEST: win32_idle_sleeps_until_woken
        // SAFETY: no security attributes and no name; the handle returned
        // is owned by the `Event` and closed once in `Drop`.
        let handle = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }?;
        Ok(Self {
            raw: handle.0.expose_provenance(),
        })
    }

    /// Sets the event: one waiter wakes, or the next wait returns at once.
    pub(crate) fn set(&self) {
        // TEST: win32_idle_sleeps_until_woken
        // SAFETY: the handle is a live event owned by `self`. A failure
        // leaves a waiter to its timeout; there is nothing else to do.
        let _ = unsafe { SetEvent(self.handle()) };
    }

    /// The event's handle, valid while `self` lives.
    pub(crate) fn handle(&self) -> HANDLE {
        HANDLE(std::ptr::with_exposed_provenance_mut::<c_void>(self.raw))
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // TEST: win32_drop_joins_the_window_thread
        // SAFETY: the handle was created by `Event::new`, is owned by
        // `self` and is closed exactly once, here.
        let _ = unsafe { CloseHandle(self.handle()) };
    }
}

/// Waits until one of `events` is set or `timeout` passes (`None`:
/// forever); whether an event was set.
pub(crate) fn wait_any(events: &[&Event], timeout: Option<Duration>) -> bool {
    let handles: Vec<HANDLE> = events.iter().map(|event| event.handle()).collect();
    if handles.is_empty() {
        return false;
    }
    let millis = timeout.map_or(INFINITE, |t| {
        u32::try_from(t.as_millis()).map_or(INFINITE - 1, |ms| ms.min(INFINITE - 1))
    });
    // TEST: win32_idle_sleeps_until_woken
    // SAFETY: every handle is a live event borrowed from `events` for the
    // whole call; the slice is not empty.
    let result = unsafe { WaitForMultipleObjects(&handles, false, millis) };
    let count = u32::try_from(handles.len()).unwrap_or(u32::MAX);
    result.0.wrapping_sub(WAIT_OBJECT_0.0) < count
}
