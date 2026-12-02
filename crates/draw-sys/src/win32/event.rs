//! An auto-reset Win32 event behind a safe type: the window thread sets
//! it, the app thread waits on it (ADR-T187-4).

#![allow(unsafe_code)]

use std::time::Duration;

use windows::Win32::Foundation::HANDLE;

/// An auto-reset event, kept as its raw handle value so that it is `Send`
/// and `Sync`; closed on drop.
#[derive(Debug)]
pub(crate) struct Event {
    raw: usize,
}

impl Event {
    /// A new auto-reset event, not set.
    pub(crate) fn new() -> windows::core::Result<Self> {
        todo!()
    }

    /// Sets the event: one waiter wakes, or the next wait returns at once.
    pub(crate) fn set(&self) {
        todo!("{}", self.raw)
    }

    /// The event's handle, valid while `self` lives.
    pub(crate) fn handle(&self) -> HANDLE {
        todo!("{}", self.raw)
    }
}

/// Waits until one of `events` is set or `timeout` passes (`None`:
/// forever); whether an event was set.
pub(crate) fn wait_any(events: &[&Event], timeout: Option<Duration>) -> bool {
    todo!("{events:?} {timeout:?}")
}
