//! The platform layer of draw: windows, input and the GL context
//! (ADR-T132-1). The [`platform`] trait is in; the backend tasks of the 2.0
//! plan fill the rest. Files here may allow `unsafe` (ADR-T127-2), each
//! primitive wrapped, documented and tested.

#![deny(unsafe_code)]

pub mod android;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod egl;
#[cfg(target_os = "linux")]
pub mod glx;
#[cfg(any(target_os = "linux", target_os = "android"))]
pub mod loader;
pub mod platform;
#[cfg(target_os = "linux")]
pub mod signal;
#[cfg(target_os = "linux")]
pub mod wayland;
pub mod win32;
#[cfg(target_os = "linux")]
pub mod x11;
