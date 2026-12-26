//! draw — a minimal, fast, keyboard-first scratch canvas for competitive programming.
//!
//! [`core`] holds all editing logic and has no dependency on the window or GPU;
//! [`shell`] is the thin layer over `draw-sys` and `draw-gfx` that feeds it input and draws its state.
//! [`theme`] holds every colour draw shows; edit it and rebuild to restyle.

#![cfg_attr(not(target_os = "android"), forbid(unsafe_code))]
#![cfg_attr(target_os = "android", deny(unsafe_code))]
// ADR-T131-1: test code may end a match with `other => panic!(…)`.
#![cfg_attr(test, allow(clippy::wildcard_enum_match_arm))]

// The pure logic and the theme live in `draw-core` (ADR-T132-1); the paths
// `draw::core` and `draw::theme` are unchanged.
pub use draw_core::core;
pub use draw_core::theme;
pub mod shell;

/// Android `NativeActivity` entry point invoked by `draw-sys` once the first
/// `ANativeWindow` EGL surface is active. The feature `library` leaves it to
/// the app that depends on this crate (ADR-T277-1).
#[cfg(all(target_os = "android", not(feature = "library")))]
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "Rust" fn __draw_android_main(platform: draw_sys::android::AndroidPlatform) {
    shell::app::run_android(platform);
}
