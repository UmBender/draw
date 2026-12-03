//! The pure Win32 message decoders (T188 AC-1 to AC-3). They need no
//! window, so they run on every OS.

use draw_sys::win32::decode::{
    SIZE_MINIMIZED, SIZE_RESTORED, SuggestedRect, WM_CLOSE, WM_DPICHANGED, WM_ENDSESSION,
    WM_QUERYENDSESSION, WM_SIZE, WindowMessage, decode, dpi_from_wparam, logical_to_physical,
    scale_from_dpi, size_from_lparam, suggested_rect, window_metrics,
};

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

/// An `LPARAM` with `low` in its low word and `high` in its high word.
fn lparam(low: u16, high: u16) -> isize {
    ((i32::from(high) << 16) | i32::from(low)) as isize
}

/// A `WPARAM` with `low` in its low word and `high` in its high word.
fn wparam(low: u16, high: u16) -> usize {
    (usize::from(high) << 16) | usize::from(low)
}

#[test]
fn size_from_lparam_reads_the_low_and_high_words() {
    // Arrange
    let packed = lparam(1280, 800);

    // Act
    let size = size_from_lparam(packed);

    // Assert
    assert_eq!(size, (1280, 800));
}

#[test]
fn size_from_lparam_ignores_the_upper_bits() {
    // Arrange: a 64-bit LPARAM with junk above the two words.
    let packed = lparam(640, 480) | !0xFFFF_FFFF;

    // Act
    let size = size_from_lparam(packed);

    // Assert
    assert_eq!(size, (640, 480));
}

#[test]
fn dpi_from_wparam_reads_the_low_word() {
    // Arrange
    let packed = wparam(144, 144);

    // Act
    let dpi = dpi_from_wparam(packed);

    // Assert
    assert_eq!(dpi, 144);
}

#[test]
fn suggested_rect_turns_edges_into_position_and_size() {
    // Arrange: left, top, right, bottom.
    let edges = [-10, 20, 1270, 820];

    // Act
    let rect = suggested_rect(edges);

    // Assert
    assert_eq!(
        rect,
        SuggestedRect {
            x: -10,
            y: 20,
            width: 1280,
            height: 800,
        }
    );
}

#[test]
fn suggested_rect_with_inverted_edges_is_empty() {
    // Arrange
    let edges = [100, 100, 50, 40];

    // Act
    let rect = suggested_rect(edges);

    // Assert
    assert_eq!((rect.width, rect.height), (0, 0));
}

#[test]
fn suggested_rect_with_extreme_edges_does_not_overflow() {
    // Arrange
    let edges = [i32::MIN, i32::MIN, i32::MAX, i32::MAX];

    // Act
    let rect = suggested_rect(edges);

    // Assert
    assert_eq!((rect.width, rect.height), (u32::MAX, u32::MAX));
}

#[test]
fn scale_from_dpi_is_dpi_over_96() {
    // Act / Assert
    assert!(close(scale_from_dpi(96), 1.0));
    assert!(close(scale_from_dpi(120), 1.25));
    assert!(close(scale_from_dpi(144), 1.5));
    assert!(close(scale_from_dpi(192), 2.0));
}

#[test]
fn scale_from_dpi_zero_is_one() {
    // Act
    let scale = scale_from_dpi(0);

    // Assert
    assert!(close(scale, 1.0));
}

#[test]
fn logical_to_physical_scales_by_dpi_and_rounds() {
    // Act / Assert
    assert_eq!(logical_to_physical(1280, 96), 1280);
    assert_eq!(logical_to_physical(1280, 144), 1920);
    assert_eq!(logical_to_physical(800, 120), 1000);
    // 101 × 1.25 = 126.25 rounds down, 102 × 1.25 = 127.5 rounds up.
    assert_eq!(logical_to_physical(101, 120), 126);
    assert_eq!(logical_to_physical(102, 120), 128);
}

#[test]
fn logical_to_physical_with_zero_dpi_keeps_the_size() {
    // Act / Assert
    assert_eq!(logical_to_physical(1280, 0), 1280);
}

#[test]
fn logical_to_physical_saturates() {
    // Act / Assert
    assert_eq!(logical_to_physical(u32::MAX, 960), u32::MAX);
}

#[test]
fn window_metrics_divides_by_the_scale() {
    // Act
    let metrics = window_metrics(1920, 1200, 144);

    // Assert
    assert!(close(metrics.width, 1280.0));
    assert!(close(metrics.height, 800.0));
    assert!(close(metrics.scale, 1.5));
}

#[test]
fn decode_size_restored_is_resize() {
    // Act
    let message = decode(WM_SIZE, SIZE_RESTORED, lparam(800, 600));

    // Assert
    assert_eq!(
        message,
        WindowMessage::Resize {
            width: 800,
            height: 600,
        }
    );
}

#[test]
fn decode_size_minimized_is_minimized() {
    // Act
    let message = decode(WM_SIZE, SIZE_MINIMIZED, 0);

    // Assert
    assert_eq!(message, WindowMessage::Minimized);
}

#[test]
fn decode_dpi_changed_reads_the_dpi() {
    // Act
    let message = decode(WM_DPICHANGED, wparam(192, 192), 0);

    // Assert
    assert_eq!(message, WindowMessage::DpiChanged { dpi: 192 });
}

#[test]
fn decode_close_is_close() {
    // Act
    let message = decode(WM_CLOSE, 0, 0);

    // Assert
    assert_eq!(message, WindowMessage::Close);
}

#[test]
fn decode_query_end_session_is_query() {
    // Act
    let message = decode(WM_QUERYENDSESSION, 0, 0);

    // Assert
    assert_eq!(message, WindowMessage::QueryEndSession);
}

#[test]
fn decode_end_session_reads_whether_it_ends() {
    // Act
    let ending = decode(WM_ENDSESSION, 1, 0);
    let cancelled = decode(WM_ENDSESSION, 0, 0);

    // Assert
    assert_eq!(ending, WindowMessage::EndSession { ending: true });
    assert_eq!(cancelled, WindowMessage::EndSession { ending: false });
}

#[test]
fn decode_other_message_is_other() {
    // Act: WM_PAINT.
    let message = decode(0x000F, 0, 0);

    // Assert
    assert_eq!(message, WindowMessage::Other);
}
