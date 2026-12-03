---
id: T191
title: Windows pen and clipboard
status: review
wave: 80
branch: task/T191-windows-pen-and-clipboard
depends_on: [T190]
adrs: []
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T191 Windows pen and clipboard

## Goal

On Windows, a pen draws with pressure and keeps every sample, and the
clipboard reads and writes text and writes images that other programs
can paste.

## Known facts (2026-11-24)

- Decisions: [[Windows port proposal]] §3.5 (pen) and §3.7 (clipboard).
- Pen: `WM_POINTER*` with `GetPointerPenInfoHistory` returns the samples
  Windows coalesced between messages, oldest last; pressure is
  `0..=1024`. `RawEvent::Tablet` takes pressure in `0..=1`. The tap rule
  of [[T34 Pen tablet input]] stays in the shell.
- `src/shell/tablet.rs` prints the tablet found at start-up
  (`--tablet`); on Windows the pen devices come from `GetPointerDevices`.
- **Nobody can test a real pen on Windows** (owner's decision 1,
  2026-11-24): CI injects pen input with
  `CreateSyntheticPointerDevice(PT_PEN)` and
  `InjectSyntheticPointerInput` (Windows 10 1809 and later).
- Clipboard: `CF_UNICODETEXT` both ways; images as the registered `PNG`
  format and `CF_DIBV5` (with alpha). `OpenClipboard` is retried briefly
  when another program holds it.
- Windows tests run only on the Windows CI job (proposal, question 7).

## Spec

`win32/mod.rs` is not owned, so no new module and no new re-export (see
the *Log*): the pure code goes in `decode.rs` (tested on every OS from
`tests/win32_pure.rs`), the Windows code in `window.rs` / `platform.rs`,
and the Windows API is inherent items of the already exported
`Win32Platform`, `Simulated` and `Win32Error`. `pen.rs` and
`clipboard.rs` are not created.

### Models (pure, `decode.rs`)

- `pub const PEN_PRESSURE_MAX: u32 = 1024;`
- `pub fn pen_pressure(raw: u32) -> f32` — `raw / 1024`, clamped to
  `0..=1`.
- `pub struct PenSample { pub x: i32, pub y: i32, pub pressure: u32,
  pub contact: bool, pub barrel: bool }` (`Debug, Clone, Copy,
  PartialEq, Eq`) — one `POINTER_PEN_INFO`: screen pixels
  (`ptPixelLocation`), raw pressure, `POINTER_FLAG_INCONTACT`,
  `PEN_FLAG_BARREL`.
- `#[derive(Debug, Default)] pub struct PenState` (private: contact,
  barrel) with `pub fn history(&mut self, newest_first: &[PenSample],
  origin: (i32, i32), out: &mut Vec<RawEvent>)`: the samples in the
  order Windows returns them (newest first), reported **oldest first**.
  Per sample, at `(x - origin.0, y - origin.1)` as `f32` and `p =
  pen_pressure(pressure)` (0 when not in contact): `Tablet { x, y,
  pressure: p }` then `PointerMove { x, y }` (always, every sample
  kept, no de-duplication); then when `contact` changed, `Tablet` again
  and `Button { Left, x, y, down: contact }`; then when `barrel`
  changed, `Tablet` and `Button { Right, .., down: barrel }` (the
  Wayland order of `wayland/pen.rs`: a `Tablet` before every event).
  `pub fn reset(&mut self)` — forgets contact and barrel
  (`WM_POINTERCAPTURECHANGED`, focus loss).
- `pub fn pen_device_name(product: &[u16]) -> String` — the UTF-16
  `productString` up to the first NUL, lossy; `"Windows Ink pen"` when
  empty.
- `pub const CLIPBOARD_ATTEMPTS: u32 = 20;` and
  `pub const CLIPBOARD_RETRY_MS: u64 = 25;` — `OpenClipboard` is tried
  20 times 25 ms apart (about half a second), then the error is
  returned.
- `pub fn dibv5_from_rgba(width: u32, height: u32, rgba: &[u8]) ->
  Option<Vec<u8>>` — a packed `CF_DIBV5`: a 124-byte `BITMAPV5HEADER`
  (`bV5Size` 124, `bV5Width` = width, `bV5Height` = **positive**
  height (bottom-up rows), `bV5Planes` 1, `bV5BitCount` 32,
  `bV5Compression` `BI_BITFIELDS` (3), `bV5SizeImage` = 4·w·h, masks
  R `0x00FF_0000`, G `0x0000_FF00`, B `0x0000_00FF`, A `0xFF00_0000`,
  `bV5CSType` `LCS_sRGB` (`0x7352_4742`), `bV5Intent`
  `LCS_GM_IMAGES` (4), the rest 0), all little-endian, then the pixels
  as BGRA, last image row first, straight (not premultiplied) alpha.
  `None` when `width` or `height` is 0, `rgba.len() != 4·w·h`, or the
  size overflows `i32`/`u32`.

### Windows API (`platform.rs`, `window.rs`)

- `Win32Platform::pen_devices() -> Vec<String>` (associated, no
  window needed): the `pen_device_name` of every `PT_PEN` device of
  `GetPointerDevices`; empty on failure.
- `Simulated::Pen { x: i32, y: i32, pressure: u32, contact: bool }`
  (client pixels): `simulate` creates once, lazily, a synthetic pen
  (`CreateSyntheticPointerDevice(PT_PEN, 1, POINTER_FEEDBACK_NONE)`,
  kept in the platform, destroyed on drop) and injects one frame with
  `InjectSyntheticPointerInput` at the screen point (`ClientToScreen`),
  flags from `contact` and the previous frame (`DOWN`/`UPDATE`/`UP`,
  `INRANGE`, `INCONTACT`). Pressure needs `PEN_MASK_PRESSURE`.
- Window thread: `WM_POINTER*` with `GetPointerType == PT_PEN` →
  `GetPointerPenInfoHistory` (two calls: count, then buffer) →
  `PenSample`s → `PenState::history` with the `ScreenToClient`
  origin; failure falls back to `GetPointerPenInfo` (one sample).
  `PT_TOUCH` still goes to `DefWindowProc`.
- Clipboard, each call opens the clipboard with the window's `HWND`
  (retried as above) and always closes it:
  - `Win32Platform::try_clipboard_text(&self) ->
    Result<Option<String>, Win32Error>` (`CF_UNICODETEXT`, up to the
    NUL; `Ok(None)` when absent);
  - `try_set_clipboard_text(&self, text: &str) -> Result<(),
    Win32Error>` (`EmptyClipboard`, UTF-16 + NUL in `GMEM_MOVEABLE`);
  - `try_set_clipboard_png(&self, png: &[u8]) -> Result<(),
    Win32Error>`: the bytes as the registered `"PNG"` format and, when
    WIC decodes them, `CF_DIBV5` from `dibv5_from_rgba`; bytes WIC
    cannot decode are still put as `"PNG"` only (no error);
  - `clipboard_png(&self) -> Option<Vec<u8>>` and
    `clipboard_dibv5(&self) -> Option<Vec<u8>>`: the raw bytes of
    those formats (the tests read them back; draw pastes text only);
  - `hold_clipboard(&self, hold: Duration) ->
    Result<std::thread::JoinHandle<()>, Win32Error>`: a test hook that
    plays "another program" — a new thread opens the clipboard (its own
    message-only window), `hold_clipboard` returns once it is open, the
    thread closes it after `hold`.
  - The `Platform` methods call the `try_` ones; an error is
    `eprintln!`ed (`draw: clipboard: …`) and `clipboard_text` gives
    `None`. Never a panic.
- WIC decoding (`IWICImagingFactory`, a memory stream from
  `SHCreateMemStream`, `IWICFormatConverter` to
  `GUID_WICPixelFormat32bppRGBA`) needs the `Win32_Graphics_Imaging`
  feature; pen injection needs `Win32_UI_Controls`; the clipboard needs
  `Win32_System_DataExchange`, `Win32_System_Memory` and
  `Win32_System_Ole` (`CF_*`). Added in the models step.

### `src/shell/tablet.rs`

- `pub fn choose_named(mode: TabletMode, pen: Option<&str>) -> Choice`
  — `choose` without the device-list parsing; `choose` becomes
  `choose_named(mode, devices.and_then(find_pen))` (same text).
- `detect` on Windows: `choose_named(mode,
  Win32Platform::pen_devices().first().map(String::as_str))`; the
  Linux path is unchanged.

### Acceptance criteria

- **AC-1** — Pen samples become `Tablet` events with pressure in
  `0..=1`, every coalesced sample kept, oldest first.
  Tests (pure, `win32_pure.rs`): `pen_pressure_1024_maps_to_one`,
  `pen_pressure_zero_is_zero`, `pen_pressure_above_1024_is_clamped`,
  `pen_history_is_reported_oldest_first`,
  `pen_history_keeps_every_sample_even_unmoved`,
  `pen_sample_is_relative_to_the_client_origin`,
  `pen_contact_change_is_a_left_button_after_its_tablet`,
  `pen_hover_reports_zero_pressure`,
  `pen_barrel_change_is_a_right_button`,
  `pen_state_reset_forgets_contact`;
  (Windows, `win32_pen.rs`)
  `win32_synthetic_pen_stroke_reports_pressure_and_history` — a
  stroke down, four updates at pressure 256/512/768/1024 and moving
  right, then up: `poll` gets a Left down, `Tablet` pressures that
  include 0.25, 0.5, 0.75 and 1.0 in that order (`approx`, 1/1024),
  x not decreasing, then a Left up.
- **AC-2** — Pen devices are listed for the start-up message.
  Tests: (pure) `pen_device_name_stops_at_the_nul`,
  `pen_device_name_empty_is_windows_ink_pen`; (`tablet.rs` unit tests)
  `choose_named_auto_with_a_pen_names_it`,
  `choose_named_auto_without_a_pen_is_mouse_mode`; (Windows,
  `win32_pen.rs`) `win32_synthetic_pen_device_is_listed` — after a
  `Simulated::Pen` frame, `Win32Platform::pen_devices()` is not empty.
- **AC-3** — Text round trip through the clipboard, with non-ASCII
  characters. Tests (Windows, `win32_clipboard.rs`):
  `win32_clipboard_text_round_trip` (`"a ∑ é 😀\nb"`: Latin, maths, an
  astral char and a newline; via `Platform::set_clipboard_text` and
  `Platform::clipboard_text`),
  `win32_clipboard_text_set_by_one_window_is_read_by_another`.
- **AC-4** — A copied image is readable as `PNG` and as `CF_DIBV5`,
  alpha kept, rows in the right order.
  Tests: (pure) `dibv5_from_rgba_keeps_alpha_and_row_order` (2×2,
  four distinct RGBA pixels with alpha 0, 64, 128, 255),
  `dibv5_header_is_v5_bitfields_srgb`,
  `dibv5_from_rgba_rejects_a_wrong_length`,
  `dibv5_from_rgba_rejects_zero_size`; (Windows, `win32_clipboard.rs`)
  `win32_clipboard_image_is_png_and_dib` — a 2×2 PNG built in the test
  (stored deflate, CRCs and Adler-32 computed in the test, no new
  dependency): `clipboard_png` gives the same bytes and
  `clipboard_dibv5` equals `dibv5_from_rgba` of the same pixels;
  `win32_clipboard_undecodable_png_is_kept_as_png_only`.
- **AC-5** — A clipboard held by another program is retried, then
  reported, never a panic. Tests (Windows, `win32_clipboard.rs`):
  `win32_busy_clipboard_is_retried_then_reported` — held 3 s:
  `try_set_clipboard_text` is `Err` after at least
  `(CLIPBOARD_ATTEMPTS - 1) · CLIPBOARD_RETRY_MS` ms and well before
  3 s; `win32_briefly_busy_clipboard_is_retried_until_free` — held
  100 ms: `try_set_clipboard_text` is `Ok` and the text reads back.

Manual check (the owner's friend): copy a selection as an image and
paste it in Paint and in a browser; copy and paste text both ways.

## Out of scope

- Pasting images into draw (draw pastes text only).
- WinTab tablets: Windows Ink only.

## Files owned

- `crates/draw-sys/src/win32/decode.rs`, `crates/draw-sys/src/win32/window.rs`,
  `crates/draw-sys/src/win32/platform.rs`
- `crates/draw-sys/Cargo.toml` (`windows` features), `Cargo.lock`
- `crates/draw-sys/tests/win32_pen.rs`, `crates/draw-sys/tests/win32_clipboard.rs`,
  `crates/draw-sys/tests/win32_pure.rs`
- `src/shell/tablet.rs` (the Windows pen listing)
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T191): specify the Windows pen and clipboard`
- [x] tests — `test(T191): add failing tests for the Windows pen and clipboard`
- [x] models — `feat(T191): add the Windows pen and clipboard types`
- [x] behaviour — `feat(T191): implement the Windows pen and clipboard`
- [x] quality — `chore(T191): pass clippy and rustfmt`

## Log

- 2026-11-24 — written from the Windows port proposal.
- 2026-12-03 — spec: branch from `task/T190-windows-keyboard-and-pointer`
  (T190 in review on the chain). Final tests and signatures named above.
- 2026-12-03 — UNATTENDED CHOICE: no `win32/pen.rs` nor
  `win32/clipboard.rs` (dropped from *Files owned*): a new module and a
  new re-export need `win32/mod.rs`, which is not owned (same as T190).
  Pure code in `decode.rs`, Windows code in `window.rs`/`platform.rs`,
  public API as inherent items of `Win32Platform` and `Simulated`.
- 2026-12-03 — UNATTENDED CHOICE: `CF_DIBV5` is made by decoding the PNG
  with WIC (`Win32_Graphics_Imaging` feature) instead of a PNG crate:
  `draw-sys` has no `png` dependency and a new dependency needs an ADR.
  Bytes WIC cannot decode are still put as `"PNG"` (the existing
  `win32.rs` test passes four fake bytes).
- 2026-12-03 — UNATTENDED CHOICE: the busy-clipboard test holds the
  clipboard through `Win32Platform::hold_clipboard` (a second thread)
  because the tests use only the `draw_sys` API (no `windows`
  dev-dependency); retry 20 × 25 ms.
- 2026-12-03 — UNATTENDED CHOICE: the pen barrel button is reported as
  `Right` and every coalesced sample gives a `Tablet` and a
  `PointerMove`, even unmoved (the AC keeps every sample).
- 2026-12-03 — tests: the named tests are in `win32_pure.rs` (red: the
  new `decode.rs` items are missing), `tablet.rs` (red: no
  `choose_named`), `win32_pen.rs` and `win32_clipboard.rs` (Windows CI
  only, not compiled on Linux). The clipboard tests take turns through
  a static `Mutex` (one system clipboard). Next: models.
- 2026-12-03 — models: the `decode.rs` items, `choose_named`,
  `Simulated::Pen` and the `Win32Platform` pen/clipboard methods exist
  with `todo!()` bodies; the `windows` features are added (`Cargo.lock`
  unchanged: features are not locked). Linux builds; the 16 pure tests and
  the 2 `choose_named` tests are red. The Windows code was not compiled
  here (no Windows target in the batch), the Windows CI checks it. Still to
  do in behaviour: the synthetic pen device field of `Win32Platform`, the
  `WM_POINTER*` pen path of `window.rs`, `choose`/`detect` through
  `choose_named`, the `Platform` clipboard methods. Next: behaviour.
- 2026-12-03 — behaviour (in progress, uncommitted): `decode.rs` bodies and
  `choose_named`/`detect` done, pure and tablet tests green. Left:
  `platform.rs` (pen device, clipboard) and `window.rs` pen path.
  `window.rs` pen path done (not compiled). `platform.rs` written too (not
  compiled: no Windows target). Left: `cargo build`/`scripts/check.sh` on
  Linux (unused imports? `HWND` import may duplicate one in scope), then
  commit `feat(T191): implement the Windows pen and clipboard`.
- 2026-12-03 — quality: `scripts/check.sh` green, including
  `clippy-windows` (the Windows code is type-checked here, so the behaviour
  commit's guesses were fixed): `GlobalFree` is in `Foundation`;
  `GetPointerDevices`, `InjectSyntheticPointerInput` and the
  `POINTER_FLAG*` items are in `UI::Input::Pointer`; `as_chunks` instead of
  `chunks_exact`; `// TEST:` markers on the new `unsafe` blocks
  (`unsafe_refs`). Test helpers only lint-fixed (`if let` instead of
  wildcard arms, `let … else` instead of `unwrap`, `chunk` allows
  `trivially_copy_pass_by_ref`), no assertion changed. Owner: run the
  Windows CI job (the pen and clipboard tests run only there) and a manual
  Windows check with a real pen and copy/paste to another program.
- 2026-12-03 — fix: after the T190 pointer fix was merged, the Windows CI
  failed `win32_synthetic_pen_stroke_reports_pressure_and_history` (run
  47117877038: no events; run 47124031497: a stray sample at x = 150
  before the stroke). The two `win32_pen.rs` tests ran in parallel and
  share the screen, so they now take turns through a static `Mutex`; no
  assertion changed. The `Simulated::Pen` hook reports on stderr a frame
  that fails to inject or whose point is not over its window.
- 2026-12-03 — still red, status back to `in-progress`:
  `win32_synthetic_pen_stroke_reports_pressure_and_history` fails on the
  Windows CI. Run 47128962838 (tests in turns): no events, and frames in
  contact had another window (not identified) under their point. Run
  47130611083 (head `5d85ddc`, window raised before the first frame): no
  such report, but only one hover sample at x = 60 arrived. Run
  47124031497 (tests in parallel) delivered the whole stroke after a stray
  sample, so the decoding path can work; why the contact frames are lost
  is not known yet.
- 2026-12-03 — fixed. Cause, from a trace of every `WM_POINTER*`,
  activation and focus message and of every injection (commits `5ab4b86`,
  `2403b47`, removed in `74e70f7`): our decoding is right whenever the
  frames arrive; the contact frames never reached the window. In the
  failing run (job 144397709537, run 47145532569 attempt 2) the DOWN and
  the first UPDATE were injected with our window in the foreground, then,
  before they were delivered, the window lost the foreground to the
  runner's Windows Terminal (`WindowsTerminal.exe`, window
  "hosted-compute-agent"). Frames 3–8 never arrived; 550 ms later only a
  frame Windows made itself (frame 9, out of range, at the last contact
  point) came. Closing the previous test's window hands the foreground to
  the terminal, and the terminal finishes taking it some milliseconds
  later, after the next test's window came to the front. The "hover
  sample at x = 60" of the earlier runs was that frame: Windows reports
  an UP frame at the last contact point, not at the point injected.
  In the runs that passed, the foreground did not change during the
  stroke.
- 2026-12-03 — fix: `Simulated::Pen`, when it creates its synthetic pen,
  waits until the foreground has stopped changing for 150 ms, calls
  `SetForegroundWindow`, and waits until the window has kept it for
  150 ms (at most 3 s; reported on stderr otherwise). A frame injected
  while another window is in the foreground is now reported on stderr
  too. Production code is unchanged; no assertion changed. With the trace
  on, run 47153490288 (`2a06a71`) hit the failing order (terminal in the
  foreground when the stroke test started): the hook waited, took the
  foreground back and the stroke arrived whole. Final commit `74e70f7`:
  run 47156287180, "windows (stable)" green twice in a row (jobs
  144431091967 and 144437735867), the two pen tests and every later test
  binary ran; gates and msrv green; coverage red only for the baseline
  (gpu 88.5 → 89.6, shell 90.7 → 91.3, win32 without a baseline: the
  integrator's `coverage-baseline.toml`).
