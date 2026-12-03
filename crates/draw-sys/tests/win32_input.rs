//! Win32 keyboard, text, mouse and wheel reaching `poll` (T190 AC-5).
//! They open real windows, so they run on the Windows CI job only.

#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::thread;
use std::time::{Duration, Instant};

use draw_sys::platform::{Platform, RawButton, RawEvent, RawKey};
use draw_sys::win32::{Simulated, Win32Platform};

/// How long a test waits for the window thread before it fails.
const PATIENCE: Duration = Duration::from_secs(5);

/// `VK_A`.
const VK_A: u16 = 0x41;

fn open() -> Win32Platform {
    Win32Platform::open("draw input test", "draw-input-test").unwrap()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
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

#[test]
fn win32_simulated_key_reaches_poll() {
    // Arrange
    let mut platform = open();

    // Act
    platform.simulate(Simulated::Key {
        vk: VK_A,
        down: true,
    });
    platform.simulate(Simulated::Key {
        vk: VK_A,
        down: false,
    });
    let seen = wait_for(&mut platform, |event| {
        matches!(
            event,
            RawEvent::Key {
                key: RawKey::Letter('A'),
                down: false,
                ..
            }
        )
    });

    // Assert
    let keys: Vec<(RawKey, bool)> = seen
        .iter()
        .filter_map(|event| {
            if let RawEvent::Key { key, down, .. } = *event {
                Some((key, down))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        keys,
        vec![(RawKey::Letter('A'), true), (RawKey::Letter('A'), false)]
    );
}

#[test]
fn win32_simulated_text_reaches_char_events() {
    // Arrange: "é" then "😀" (U+1F600 as the pair D83D DE00).
    let mut platform = open();

    // Act
    platform.simulate(Simulated::Char(0x00E9));
    platform.simulate(Simulated::Char(0xD83D));
    platform.simulate(Simulated::Char(0xDE00));
    let seen = wait_for(&mut platform, |event| {
        matches!(
            event,
            RawEvent::Char {
                ch: '\u{1F600}',
                ..
            }
        )
    });

    // Assert
    let chars: String = seen
        .iter()
        .filter_map(|event| {
            if let RawEvent::Char { ch, .. } = *event {
                Some(ch)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(chars, "é\u{1F600}");
}

#[test]
fn win32_simulated_mouse_buttons_and_motion_reach_poll() {
    // Arrange
    let mut platform = open();

    // Act: move to (10, 20), press the first button at (30, 40), release.
    platform.simulate(Simulated::Pointer {
        x: 10,
        y: 20,
        buttons: 0,
    });
    platform.simulate(Simulated::Pointer {
        x: 30,
        y: 40,
        buttons: 0b1,
    });
    platform.simulate(Simulated::Pointer {
        x: 30,
        y: 40,
        buttons: 0,
    });
    let seen = wait_for(&mut platform, |event| {
        matches!(
            event,
            RawEvent::Button {
                button: RawButton::Left,
                down: false,
                ..
            }
        )
    });

    // Assert
    let pointer: Vec<RawEvent> = seen
        .into_iter()
        .filter(|event| {
            matches!(
                event,
                RawEvent::PointerMove { .. } | RawEvent::Button { .. }
            )
        })
        .collect();
    assert_eq!(pointer.len(), 4, "{pointer:?}");
    assert!(
        matches!(pointer[0], RawEvent::PointerMove { x, y } if close(x, 10.0) && close(y, 20.0))
    );
    assert!(
        matches!(pointer[1], RawEvent::PointerMove { x, y } if close(x, 30.0) && close(y, 40.0))
    );
    assert!(matches!(
        pointer[2],
        RawEvent::Button { button: RawButton::Left, x, y, down: true } if close(x, 30.0) && close(y, 40.0)
    ));
    assert!(matches!(
        pointer[3],
        RawEvent::Button {
            button: RawButton::Left,
            down: false,
            ..
        }
    ));
}

#[test]
fn win32_simulated_wheel_reaches_poll() {
    // Arrange
    let mut platform = open();

    // Act: one notch forward, then half a notch tilted right.
    platform.simulate(Simulated::Wheel {
        delta: 120,
        horizontal: false,
    });
    platform.simulate(Simulated::Wheel {
        delta: 60,
        horizontal: true,
    });
    let seen = wait_for(
        &mut platform,
        |event| matches!(event, RawEvent::Wheel { dx, .. } if *dx != 0.0),
    );

    // Assert
    let wheels: Vec<(f32, f32)> = seen
        .iter()
        .filter_map(|event| {
            if let RawEvent::Wheel { dx, dy } = *event {
                Some((dx, dy))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(wheels.len(), 2, "{wheels:?}");
    assert!(close(wheels[0].0, 0.0) && close(wheels[0].1, 1.0));
    assert!(close(wheels[1].0, -0.5) && close(wheels[1].1, 0.0));
}
