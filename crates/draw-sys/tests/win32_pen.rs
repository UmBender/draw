//! Win32 pen input through a synthetic pen (T191 AC-1, AC-2). Nobody can
//! test a real pen on Windows, so CI injects one; Windows CI job only.

#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use draw_sys::platform::{Platform, RawButton, RawEvent};
use draw_sys::win32::{Simulated, Win32Platform};

/// How long a test waits for the window thread before it fails.
const PATIENCE: Duration = Duration::from_secs(5);

/// One test at a time owns the screen: a synthetic pen frame goes to
/// whatever window is under its point, the other test's included.
static SCREEN: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    SCREEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn open() -> Win32Platform {
    Win32Platform::open("draw pen test", "draw-pen-test").unwrap()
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

fn is_left(event: &RawEvent, pressed: bool) -> bool {
    matches!(
        event,
        RawEvent::Button { button: RawButton::Left, down, .. } if *down == pressed
    )
}

#[test]
fn win32_synthetic_pen_stroke_reports_pressure_and_history() {
    // Arrange
    let _turn = turn();
    let mut platform = open();
    let pen = |x, pressure, contact| Simulated::Pen {
        x,
        y: 40,
        pressure,
        contact,
    };

    // Act: down, four updates moving right, then up.
    platform.simulate(pen(20, 128, true));
    for (step, pressure) in [256, 512, 768, 1024].into_iter().enumerate() {
        let x = 30 + 10 * i32::try_from(step).unwrap();
        platform.simulate(pen(x, pressure, true));
        thread::sleep(Duration::from_millis(20));
    }
    platform.simulate(pen(70, 0, false));
    let seen = wait_for(&mut platform, |event| is_left(event, false));

    // Assert
    let down = seen.iter().position(|event| is_left(event, true));
    let up = seen.iter().rposition(|event| is_left(event, false));
    assert!(
        matches!((down, up), (Some(d), Some(u)) if d < u),
        "{seen:?}"
    );
    let tablets: Vec<(f32, f32)> = seen
        .iter()
        .filter_map(|event| {
            if let RawEvent::Tablet { x, pressure, .. } = *event {
                Some((x, pressure))
            } else {
                None
            }
        })
        .collect();
    assert!(
        tablets.iter().all(|&(_, p)| (0.0..=1.0).contains(&p)),
        "{tablets:?}"
    );
    assert!(
        tablets.windows(2).all(|pair| pair[0].0 <= pair[1].0),
        "x must not decrease: {tablets:?}"
    );
    let mut wanted = [0.25_f32, 0.5, 0.75, 1.0].into_iter().peekable();
    for &(_, pressure) in &tablets {
        if wanted
            .peek()
            .is_some_and(|&p| (p - pressure).abs() <= 1.0 / 1024.0)
        {
            wanted.next();
        }
    }
    assert_eq!(wanted.next(), None, "pressures in order: {tablets:?}");
}

#[test]
fn win32_synthetic_pen_device_is_listed() {
    // Arrange
    let _turn = turn();
    let mut platform = open();

    // Act: the first frame creates the synthetic pen.
    platform.simulate(Simulated::Pen {
        x: 20,
        y: 20,
        pressure: 0,
        contact: false,
    });
    let _ = wait_for(&mut platform, |event| {
        matches!(event, RawEvent::Tablet { .. })
    });

    // Assert
    let devices = Win32Platform::pen_devices();
    assert!(!devices.is_empty(), "no pen listed");
    assert!(devices.iter().all(|name| !name.is_empty()), "{devices:?}");
}
