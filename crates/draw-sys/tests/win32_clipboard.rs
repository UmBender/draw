//! The Win32 clipboard: text both ways, images as `PNG` and `CF_DIBV5`,
//! a busy clipboard retried (T191 AC-3 to AC-5). The clipboard is shared
//! by the whole session, so the tests take turns; Windows CI job only.

#![cfg(windows)]
#![allow(clippy::unwrap_used)]

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use draw_sys::platform::Platform;
use draw_sys::win32::Win32Platform;
use draw_sys::win32::decode::{CLIPBOARD_ATTEMPTS, CLIPBOARD_RETRY_MS, dibv5_from_rgba};

/// One test at a time owns the system clipboard.
static CLIPBOARD: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    CLIPBOARD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn open(name: &str) -> Win32Platform {
    Win32Platform::open(name, "draw-clipboard-test").unwrap()
}

/// The CRC-32 of PNG chunks (bitwise, polynomial `0xEDB8_8320`).
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1_u32, 0_u32);
    for &byte in bytes {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

#[allow(clippy::trivially_copy_pass_by_ref)] // reads as `b"IHDR"` at the call sites
fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
    let start = png.len();
    png.extend_from_slice(kind);
    png.extend_from_slice(data);
    let crc = crc32(&png[start..]);
    png.extend_from_slice(&crc.to_be_bytes());
}

/// A non-interlaced 8-bit RGBA PNG of `rgba`, its pixels in one stored
/// (uncompressed) deflate block.
fn png_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let row = 4 * usize::try_from(width).unwrap();
    let mut raw = Vec::new();
    for line in rgba.chunks(row) {
        raw.push(0); // filter: none
        raw.extend_from_slice(line);
    }
    let len = u16::try_from(raw.len()).unwrap();
    let mut zlib = vec![0x78, 0x01, 0x01];
    zlib.extend_from_slice(&len.to_le_bytes());
    zlib.extend_from_slice(&(!len).to_le_bytes());
    zlib.extend_from_slice(&raw);
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    png
}

/// Top row (10,20,30,0) (40,50,60,64), bottom row (70,80,90,128)
/// (100,110,120,255).
const RGBA_2X2: [u8; 16] = [
    10, 20, 30, 0, 40, 50, 60, 64, //
    70, 80, 90, 128, 100, 110, 120, 255,
];

#[test]
fn win32_clipboard_text_round_trip() {
    // Arrange
    let _turn = turn();
    let mut platform = open("draw clipboard text");
    let text = "a ∑ é 😀\nb";

    // Act
    platform.set_clipboard_text(text);
    let back = platform.clipboard_text();

    // Assert
    assert_eq!(back.as_deref(), Some(text));
}

#[test]
fn win32_clipboard_text_set_by_one_window_is_read_by_another() {
    // Arrange
    let _turn = turn();
    let writer = open("draw clipboard writer");
    let reader = open("draw clipboard reader");

    // Act
    writer
        .try_set_clipboard_text("from the other window")
        .unwrap();
    let back = reader.try_clipboard_text().unwrap();

    // Assert
    assert_eq!(back.as_deref(), Some("from the other window"));
}

#[test]
fn win32_clipboard_image_is_png_and_dib() {
    // Arrange
    let _turn = turn();
    let platform = open("draw clipboard image");
    let png = png_rgba(2, 2, &RGBA_2X2);

    // Act
    platform.try_set_clipboard_png(&png).unwrap();

    // Assert
    assert_eq!(platform.clipboard_png(), Some(png));
    assert_eq!(
        platform.clipboard_dibv5(),
        Some(dibv5_from_rgba(2, 2, &RGBA_2X2).unwrap())
    );
}

#[test]
fn win32_clipboard_undecodable_png_is_kept_as_png_only() {
    // Arrange
    let _turn = turn();
    let platform = open("draw clipboard bad image");
    let bytes = vec![1, 2, 3, 4];

    // Act
    platform.try_set_clipboard_png(&bytes).unwrap();

    // Assert
    assert_eq!(platform.clipboard_png(), Some(bytes));
    assert_eq!(platform.clipboard_dibv5(), None);
}

#[test]
fn win32_busy_clipboard_is_retried_then_reported() {
    // Arrange: "another program" holds the clipboard for 3 s.
    let _turn = turn();
    let platform = open("draw clipboard busy");
    let holder = platform.hold_clipboard(Duration::from_secs(3)).unwrap();
    let least = Duration::from_millis(u64::from(CLIPBOARD_ATTEMPTS - 1) * CLIPBOARD_RETRY_MS);

    // Act
    let start = Instant::now();
    let result = platform.try_set_clipboard_text("never");
    let took = start.elapsed();

    // Assert
    assert!(result.is_err(), "{result:?}");
    assert!(took >= least, "gave up after {took:?}");
    assert!(took < Duration::from_millis(2500), "waited {took:?}");
    holder.join().unwrap();
}

#[test]
fn win32_briefly_busy_clipboard_is_retried_until_free() {
    // Arrange: "another program" holds the clipboard for 100 ms.
    let _turn = turn();
    let platform = open("draw clipboard briefly busy");
    let holder = platform.hold_clipboard(Duration::from_millis(100)).unwrap();

    // Act
    let result = platform.try_set_clipboard_text("after the wait");

    // Assert
    assert!(result.is_ok(), "{result:?}");
    holder.join().unwrap();
    assert_eq!(
        platform.try_clipboard_text().unwrap().as_deref(),
        Some("after the wait")
    );
}
