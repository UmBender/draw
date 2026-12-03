//! The Win32 window thread and `Win32Platform` (T188 AC-1 to AC-6). They
//! open real windows, so they run on the Windows CI job only.

#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::{Duration, Instant};

use draw_sys::platform::{Platform, RawEvent, WindowMetrics};
use draw_sys::win32::decode::logical_to_physical;
use draw_sys::win32::{Simulated, Win32Platform, is_window};

/// How long a test waits for the window thread before it fails.
const PATIENCE: Duration = Duration::from_secs(5);

fn open() -> Win32Platform {
    Win32Platform::open("draw test", "draw-test").unwrap()
}

fn close(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
    }
}

/// Polls until `done` accepts an event or [`PATIENCE`] runs out; the
/// events seen are returned either way.
fn wait_for(platform: &mut Win32Platform, done: impl Fn(&RawEvent) -> bool) -> Vec<RawEvent> {
    let deadline = Instant::now() + PATIENCE;
    let mut seen = Vec::new();
    let mut events = Vec::new();
    while Instant::now() < deadline {
        events.clear();
        platform.poll(&mut events);
        seen.extend_from_slice(&events);
        if events.iter().any(&done) {
            return seen;
        }
        thread::sleep(Duration::from_millis(10));
    }
    seen
}

/// Polls until `done` holds or [`PATIENCE`] runs out.
fn wait_until(platform: &mut Win32Platform, done: impl Fn(&Win32Platform) -> bool) -> bool {
    let deadline = Instant::now() + PATIENCE;
    let mut events = Vec::new();
    while Instant::now() < deadline {
        events.clear();
        platform.poll(&mut events);
        if done(platform) {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

/// Whether `event` is a resize to about `width × height` logical pixels.
fn resized_to(event: &RawEvent, width: f32, height: f32) -> bool {
    matches!(event, RawEvent::Resize(m) if close(m.width, width, 1.0) && close(m.height, height, 1.0))
}

/// Whether `metrics` is the client size `client` at `scale`.
fn matches_client(metrics: WindowMetrics, client: (u32, u32), scale: f32) -> bool {
    close(metrics.scale, scale, 1e-4)
        && close(metrics.width, client.0 as f32 / scale, 0.01)
        && close(metrics.height, client.1 as f32 / scale, 0.01)
}

#[test]
fn win32_window_opens_with_title_and_logical_size() {
    // Arrange, Act
    let mut platform = open();

    // Assert
    assert_eq!(platform.title(), "draw test");
    assert_eq!(platform.class_name(), "draw-test");
    let dpi = platform.dpi();
    assert!(dpi >= 96, "dpi {dpi}");
    let requested = platform.requested_size();
    assert_eq!(
        requested,
        (
            logical_to_physical(1280, dpi),
            logical_to_physical(800, dpi)
        )
    );
    // A small screen may clamp the window; it never grows past the request.
    let client = platform.client_size();
    assert!(client.0 > 0 && client.1 > 0, "client {client:?}");
    assert!(
        client.0 <= requested.0 && client.1 <= requested.1,
        "client {client:?}, requested {requested:?}"
    );
    let metrics = platform.window();
    assert!(
        matches_client(metrics, client, dpi as f32 / 96.0),
        "{metrics:?} for {client:?}"
    );
}

#[test]
fn win32_window_uses_the_dark_title_bar() {
    // Arrange, Act
    let platform = open();

    // Assert
    assert!(platform.dark_title_bar());
}

#[test]
fn win32_resize_reaches_window_metrics() {
    // Arrange
    let mut platform = open();

    // Act
    platform.set_logical_size(640, 400);
    let seen = wait_for(&mut platform, |e| resized_to(e, 640.0, 400.0));

    // Assert
    assert!(
        seen.iter().any(|e| resized_to(e, 640.0, 400.0)),
        "events: {seen:?}"
    );
    let metrics = platform.window();
    assert!(close(metrics.width, 640.0, 1.0), "{metrics:?}");
    assert!(close(metrics.height, 400.0, 1.0), "{metrics:?}");
}

#[test]
fn win32_dpi_change_updates_the_scale() {
    // Arrange: a small window, so twice its size fits any screen.
    let mut platform = open();
    platform.set_logical_size(320, 200);
    wait_for(&mut platform, |e| resized_to(e, 320.0, 200.0));

    // Act
    platform.simulate(Simulated::DpiChanged(192));
    let seen = wait_for(
        &mut platform,
        |e| matches!(e, RawEvent::Resize(m) if close(m.scale, 2.0, 1e-4)),
    );

    // Assert
    assert!(
        seen.iter()
            .any(|e| matches!(e, RawEvent::Resize(m) if close(m.scale, 2.0, 1e-4))),
        "events: {seen:?}"
    );
    assert_eq!(platform.dpi(), 192);
    let client = platform.client_size();
    let metrics = platform.window();
    assert!(
        matches_client(metrics, client, 2.0),
        "{metrics:?} for {client:?}"
    );
}

#[test]
fn win32_close_sets_close_requested() {
    // Arrange
    let mut platform = open();
    assert!(!platform.close_requested());

    // Act
    platform.simulate(Simulated::Close);
    let closed = wait_until(&mut platform, Win32Platform::close_requested);

    // Assert: the app decides; the window is still there.
    assert!(closed);
    assert!(!platform.session_ending());
    assert!(is_window(platform.handle()));
}

#[test]
fn win32_end_session_reports_quit() {
    // Arrange
    let mut platform = open();

    // Act
    platform.simulate(Simulated::EndSession);
    let ending = wait_until(&mut platform, Win32Platform::session_ending);

    // Assert: a quit the app flushes, then dropping releases the window
    // thread from its flush wait at once (ADR-T188-1).
    assert!(ending);
    assert!(platform.close_requested());
    let start = Instant::now();
    drop(platform);
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn win32_idle_wakes_on_schedule_update() {
    // Arrange
    let mut platform = open();
    wait_until(&mut platform, |_| true);

    // Act
    platform.schedule_update();
    let start = Instant::now();
    block_on(platform.next_idle());

    // Assert
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn win32_idle_sleeps_until_woken() {
    // Arrange
    let mut platform = open();
    let waker = platform.waker();
    let woken = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&woken);
    let wake_after = Duration::from_millis(300);
    let start = Instant::now();
    let helper = thread::spawn(move || {
        thread::sleep(wake_after);
        flag.store(true, Ordering::SeqCst);
        waker.wake();
    });

    // Act: idle until the helper wakes the app thread. The opening
    // events may end the first waits; a busy loop would spin many times.
    let mut events = Vec::new();
    let mut waits = 0;
    while !woken.load(Ordering::SeqCst) && waits < 50 {
        block_on(platform.next_idle());
        platform.poll(&mut events);
        waits += 1;
    }
    helper.join().unwrap();

    // Assert
    assert!(woken.load(Ordering::SeqCst));
    assert!(waits <= 5, "{waits} waits");
    assert!(start.elapsed() >= Duration::from_millis(250));
}

#[test]
fn win32_app_thread_wakes_during_a_modal_loop() {
    // Arrange: the window thread enters a modal loop, as it does while the
    // user drags the window; a watchdog bounds the idle waits.
    let mut platform = open();
    platform.simulate(Simulated::EnterModalLoop);
    assert!(wait_until(&mut platform, Win32Platform::in_modal_loop));
    let waker = platform.waker();
    let done = Arc::new(AtomicBool::new(false));
    let stop = Arc::clone(&done);
    let watchdog = thread::spawn(move || {
        let deadline = Instant::now() + PATIENCE;
        while !stop.load(Ordering::SeqCst) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(200));
            waker.wake();
        }
    });

    // Act
    platform.set_logical_size(500, 300);
    let deadline = Instant::now() + PATIENCE;
    let mut events = Vec::new();
    let mut resized = false;
    while !resized && Instant::now() < deadline {
        block_on(platform.next_idle());
        events.clear();
        platform.poll(&mut events);
        resized = events.iter().any(|e| resized_to(e, 500.0, 300.0));
    }
    let still_modal = platform.in_modal_loop();
    done.store(true, Ordering::SeqCst);
    watchdog.join().unwrap();
    platform.simulate(Simulated::LeaveModalLoop);

    // Assert
    assert!(resized);
    assert!(still_modal);
    assert!(wait_until(&mut platform, |p| !p.in_modal_loop()));
}

#[test]
fn win32_drop_joins_the_window_thread() {
    // Arrange
    let platform = open();
    let handle = platform.handle();
    assert!(is_window(handle));

    // Act
    drop(platform);

    // Assert
    assert!(!is_window(handle));
}

#[test]
fn win32_platform_input_parts_return_nothing() {
    // Arrange
    let mut platform = open();

    // Act
    platform.set_clipboard_text("draw");
    platform.set_clipboard_png(&[0x89, b'P', b'N', b'G']);
    let text = platform.clipboard_text();
    let seen = wait_for(&mut platform, |_| false);

    // Assert: input comes with T190 and T191.
    assert_eq!(text, None);
    assert!(
        seen.iter()
            .all(|e| matches!(e, RawEvent::Resize(_) | RawEvent::Focus(_))),
        "events: {seen:?}"
    );
}
