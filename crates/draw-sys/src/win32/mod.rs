//! Windows primitives (ADR-T187-2): safe wrappers over the `windows` crate.
//!
//! [`decode`] is pure and compiled on every OS, so its tests run on Linux;
//! the rest needs Windows. The window lives on its own thread
//! (ADR-T187-4): `Win32Platform` is the app thread's side of it.

#[cfg(windows)]
pub mod crash;
pub mod decode;
#[cfg(windows)]
mod event;
#[cfg(windows)]
pub mod folders;
#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod window;

#[cfg(windows)]
pub use platform::{
    Simulated, Win32Error, Win32Platform, Win32Waker, is_window, process_window, send_simulated,
};
