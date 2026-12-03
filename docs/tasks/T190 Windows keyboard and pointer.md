---
id: T190
title: Windows keyboard and pointer
status: review
wave: 79
branch: task/T190-windows-keyboard-and-pointer
depends_on: [T188]
adrs: []
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T190 Windows keyboard and pointer

## Goal

The Win32 platform reports keys, typed text, mouse buttons, motion and
the wheel as `RawEvent`s, with every message decoded by pure functions
that Linux CI tests too.

## Known facts (2026-11-24)

- Decisions: [[Windows port proposal]] §3.5.
- `RawKey` has `Letter(char)`, `Digit`, named keys and `Other(u32)`;
  `RawMods` has shift, ctrl and alt; `Key` and `Char` events carry
  `repeat` (`crates/draw-sys/src/platform.rs`).
- Keys: `WM_KEYDOWN`/`WM_KEYUP` and `WM_SYSKEYDOWN`/`WM_SYSKEYUP`;
  bit 30 of `lParam` is the repeat flag. Letters come from the layout's
  virtual-key codes. Text comes from `WM_CHAR`, with UTF-16 surrogate
  pairs joined and dead keys through `TranslateMessage`.
- AltGr arrives as a synthetic left Ctrl with the same message time as
  the right Alt that follows: typing with AltGr must never fire a Ctrl
  shortcut (Brazilian ABNT2 and other layouts).
- Pointer: `EnableMouseInPointer(TRUE)` (set in T188) sends the mouse as
  `WM_POINTER*`; pen samples are [[T191 Windows pen and clipboard]].
- Wheel: `WM_MOUSEWHEEL`/`WM_MOUSEHWHEEL`, 120 units per notch;
  precision touchpads send fractions. `src/shell/backend.rs` holds the
  per-backend wheel units.
- Windows tests run only on the Windows CI job (proposal, question 7).

## Spec

Pure tests live in `crates/draw-sys/tests/win32_pure.rs` (they run on
Linux CI too); Windows tests in `crates/draw-sys/tests/win32_input.rs`
(new, `#![cfg(windows)]`); the shell unit test in `src/shell/backend.rs`.

### Pure API (all in `crates/draw-sys/src/win32/decode.rs`)

Constants (documented values): `WM_KEYDOWN = 0x0100`, `WM_KEYUP =
0x0101`, `WM_CHAR = 0x0102`, `WM_SYSKEYDOWN = 0x0104`, `WM_SYSKEYUP =
0x0105`, `WM_SYSCHAR = 0x0106`, `WM_MOUSEWHEEL = 0x020A`,
`WM_MOUSEHWHEEL = 0x020E`, `WM_POINTERUPDATE = 0x0245`,
`WM_POINTERDOWN = 0x0246`, `WM_POINTERUP = 0x0247`, `WHEEL_DELTA: f32 =
120.0`, and the `VK_*` codes the mapping below uses. The `WM_*`
constants are `u32`, the `VK_*` constants `u16`.

- `pub fn raw_key(wparam: usize, lparam: isize) -> RawKey` — `wparam` is
  the virtual key, `lparam` bit 24 the extended flag, bits 16..24 the
  scan code. `0x41..=0x5A` → `Letter('A'..='Z')`; `0x30..=0x39` →
  `Digit(0..=9)`; `VK_ESCAPE 0x1B`, `VK_SPACE 0x20`, `VK_TAB 0x09`,
  `VK_BACK 0x08`, `VK_DELETE 0x2E`, `VK_RETURN 0x0D`, `VK_HOME 0x24`,
  `VK_END 0x23`, `VK_LEFT 0x25`, `VK_UP 0x26`, `VK_RIGHT 0x27`,
  `VK_DOWN 0x28`, `VK_OEM_4 0xDB` (`BracketLeft`), `VK_OEM_6 0xDD`
  (`BracketRight`) to their named keys; `VK_SHIFT 0x10` →
  `RightShift` when the scan code is `0x36`, else `LeftShift`;
  `VK_CONTROL 0x11` / `VK_MENU 0x12` → `Right*` when extended, else
  `Left*`; `VK_LSHIFT..=VK_RMENU (0xA0..=0xA5)` → their side directly;
  anything else → `Other(vk)`.
- `pub fn repeat_from_lparam(lparam: isize) -> bool` — bit 30.
- `pub struct KeyMessage { pub message: u32, pub wparam: usize, pub
  lparam: isize, pub time: u32 }` (`Debug, Clone, Copy, PartialEq, Eq`).
- `pub fn is_altgr_ctrl(ctrl: &KeyMessage, next: Option<&KeyMessage>) ->
  bool` — `ctrl` is a non-extended `VK_CONTROL` down (`WM_KEYDOWN` or
  `WM_SYSKEYDOWN`) and `next` is an extended `VK_MENU` down with the same
  `time`.
- `pub struct KeyboardState` (`Debug, Default`): tracks shift, ctrl, alt
  and AltGr from the key messages it sees, plus a `Utf16Joiner`.
  - `pub fn key(&mut self, message: &KeyMessage, next:
    Option<&KeyMessage>) -> Option<RawEvent>` — a `RawEvent::Key` with
    `down` from the message kind, `repeat` from bit 30 on a down (an up
    is never a repeat: bit 30 is always set on it) and `mods` *after*
    this key (a Shift down carries `shift: true`). An AltGr synthetic
    Ctrl down (by `is_altgr_ctrl`) returns `None` and starts AltGr; while
    AltGr is held the left Ctrl up returns `None`, the right Alt is a
    `Key { RightAlt }` and `mods` carry neither ctrl nor alt; the right
    Alt up ends AltGr. Messages that are not key messages return `None`.
  - `pub fn text(&mut self, wparam: usize, lparam: isize) ->
    Option<RawEvent>` — one UTF-16 unit of `WM_CHAR`/`WM_SYSCHAR`
    through the joiner; a `RawEvent::Char` with the current `mods` and
    `repeat` from bit 30, `None` for half a pair, a lone surrogate or a
    control character (`char::is_control`, like the X11 and Wayland
    backends: Backspace, Enter and Tab come as keys).
  - `pub fn reset(&mut self)` — forgets held modifiers, AltGr and half a
    pair (focus lost).
- `pub struct Utf16Joiner` (`Debug, Default`) with `pub fn push(&mut
  self, unit: u16) -> Option<char>`: a high surrogate waits; a low one
  after it joins; a low one alone is dropped; a high one followed by a
  non-low unit is dropped and the new unit is decoded on its own.
- `pub fn client_point(lparam: isize, origin: (i32, i32)) -> (f32, f32)`
  — the signed screen point of `WM_POINTER*` (`GET_X_LPARAM`,
  `GET_Y_LPARAM`) minus the client origin in screen pixels: physical
  pixels (the process is per-monitor DPI aware v2), no DPI scaling.
- `pub fn pointer_buttons(wparam: usize) -> u8` — the high word's
  `POINTER_FLAG_FIRSTBUTTON 0x10` … `FIFTHBUTTON 0x100` as bits 0..5
  (first, second, third, fourth, fifth).
- `pub struct PointerState` (`Debug, Default`) with `pub fn update(&mut
  self, buttons: u8, x: f32, y: f32, out: &mut Vec<RawEvent>)`: a
  `PointerMove` when the point differs from the last one (always the
  first time), then one `Button` per changed bit in bit order — first →
  `Left`, second → `Right`, third → `Middle`, fourth and fifth → `Other`
  — at `(x, y)`.
- `pub fn wheel(message: u32, wparam: usize) -> Option<RawEvent>` — the
  signed high word of `wparam` over `WHEEL_DELTA`, unrounded:
  `WM_MOUSEWHEEL` → `dy = +delta / 120` (forward is positive, like X11
  button 4), `WM_MOUSEHWHEEL` → `dx = -delta / 120` (tilt right is
  negative, like X11 button 7); other messages `None`; a zero delta
  `None`.

### Acceptance criteria

- **AC-1** — Virtual keys map to `RawKey` (letters, digits, named keys,
  modifier sides), with `repeat` from bit 30.
  Tests (pure): `vk_letters_and_digits_map_to_raw_keys`,
  `vk_named_keys_map_to_raw_keys`, `vk_modifier_sides_map_to_raw_keys`,
  `vk_unknown_is_other`, `repeat_bit_sets_repeat`,
  `key_events_carry_mods_and_down`.
- **AC-2** — Text: `WM_CHAR` becomes `Char`, surrogate pairs joined, a
  lone surrogate dropped, control characters dropped.
  Tests (pure): `utf16_surrogate_pairs_join`, `lone_surrogate_is_dropped`,
  `high_surrogate_then_bmp_keeps_the_bmp_char`,
  `control_characters_are_not_text`, `char_events_carry_repeat_and_mods`.
- **AC-3** — AltGr: the synthetic left Ctrl before right Alt is not a
  Ctrl press (down nor up), characters typed with AltGr carry no ctrl,
  a real Ctrl+Alt still is Ctrl and Alt; `reset` drops held modifiers.
  Tests (pure): `altgr_pair_is_not_ctrl`,
  `altgr_detection_needs_the_same_time_and_sides`, `altgr_release_is_not_ctrl`,
  `altgr_char_has_no_ctrl`, `real_ctrl_alt_is_ctrl_and_alt`,
  `ctrl_alone_waiting_for_no_next_is_ctrl`, `reset_clears_held_mods`,
  `reset_ends_altgr`.
- **AC-4** — Pointer motion and buttons in physical pixels (negative
  screen coordinates on a left monitor included); the wheel in notches,
  fractions added up.
  Tests (pure): `pointer_coordinates_are_physical`,
  `pointer_negative_screen_coordinates_decode`,
  `pointer_button_flags_map_to_buttons`,
  `pointer_state_emits_move_then_button_changes`,
  `pointer_state_skips_unchanged_move`, `wheel_delta_120_is_one_notch`,
  `wheel_horizontal_sign_matches_x11`, `touchpad_wheel_fractions_add_up`,
  `wheel_ignores_other_messages`;
  `wheel_unit_for_windows` (`backend.rs`: `pub const
  WINDOWS_WHEEL_UNITS_PER_NOTCH: f32 = 1.0`, the platform already
  reports notches).
- **AC-5** — Input posted to the window reaches `poll` as `RawEvent`s.
  New `Simulated` variants in `platform.rs`: `Key { vk: u16, down: bool
  }`, `Char(u16)`, `Pointer { x: i32, y: i32, buttons: u8 }` (client
  pixels, turned into screen pixels with `ClientToScreen` before the
  `WM_POINTERUPDATE` is posted, the flags in the high word),
  `Wheel { delta: i16, horizontal: bool }`; `simulate` posts them to the
  window thread, which handles them through the same `window_proc` path
  as real messages.
  Tests (Windows): `win32_simulated_key_reaches_poll`,
  `win32_simulated_text_reaches_char_events`,
  `win32_simulated_mouse_buttons_and_motion_reach_poll`,
  `win32_simulated_wheel_reaches_poll`.

### Window-thread wiring (`window.rs`, behaviour step)

- Key messages: `PeekMessageW(PM_NOREMOVE)` gives `next` for
  `KeyboardState::key`; `WM_SYSKEYDOWN`/`UP` of Alt+F4 still go to
  `DefWindowProc` after the event is sent (the window keeps closing).
- `WM_POINTER*`: `GetPointerType`; `PT_PEN` and `PT_TOUCH` go to
  `DefWindowProc` (pen is T191); `PT_MOUSE`, or a failed lookup (a
  posted simulated message has no pointer record), is the mouse:
  `ScreenToClient` origin, `pointer_buttons`, `PointerState::update`.
- `WM_KILLFOCUS` calls `KeyboardState::reset`.

Manual check (the owner's friend): shortcuts and typing on their own
keyboard layout, including AltGr characters inside a text block.

## Out of scope

- Pen and clipboard ([[T191 Windows pen and clipboard]]).
- IME composition (draw's text is ASCII and TeX).

## Files owned

- `crates/draw-sys/src/win32/decode.rs` (the pure decoders; no
  `input.rs`, see the *Log*),
  `crates/draw-sys/src/win32/window.rs` (message dispatch),
  `crates/draw-sys/src/win32/platform.rs`
- `crates/draw-sys/tests/win32_input.rs`, `crates/draw-sys/tests/win32_pure.rs`
- `src/shell/backend.rs` (the Windows wheel unit)
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T190): specify Windows keyboard and pointer`
- [x] tests — `test(T190): add failing tests for Windows input`
- [x] models — `feat(T190): add the Windows input decoders`
- [x] behaviour — `feat(T190): implement Windows keyboard and pointer`
- [x] quality — `chore(T190): pass clippy and rustfmt`

## Log

- 2026-11-24 — written from the Windows port proposal.
- 2026-12-03 — spec: branch from `task/T189-direct3d-11-gpu` (T188 and
  T189 in review on the chain). Final tests named above.
- 2026-12-03 — UNATTENDED CHOICE: no `win32/input.rs`; the decoders go
  in `decode.rs`. A new module needs `pub mod input;` in
  `win32/mod.rs`, which is not in *Files owned*.
- 2026-12-03 — UNATTENDED CHOICE: AC-5 posts messages through new
  `Simulated` variants instead of `SendInput`: `SendInput` needs the
  `Win32_UI_Input_KeyboardAndMouse` feature in `crates/draw-sys/Cargo.toml`
  (not owned) and a foreground window, which CI does not promise. Tests
  renamed `win32_simulated_*`.
- 2026-12-03 — UNATTENDED CHOICE: the wheel reports unrounded fractional
  notches (`delta / 120`) per message, so touchpad fractions add up in
  the shell; `WINDOWS_WHEEL_UNITS_PER_NOTCH = 1.0` in `backend.rs`
  instead of a `Backend::Windows` variant (main's wiring is T192).
- 2026-12-03 — UNATTENDED CHOICE: modifiers are tracked from the key
  messages by `KeyboardState` (pure, testable) instead of
  `GetKeyState`; `WM_KILLFOCUS` resets them. AltGr held reports neither
  ctrl nor alt, like X11's level-3 shift.
- 2026-12-03 — tests: pure tests appended to `win32_pure.rs`, Windows
  tests in `win32_input.rs`, `wheel_unit_for_windows` in `backend.rs`
  (red: the decoders, `Simulated` variants and the constant do not exist
  yet). UNATTENDED CHOICE: a key up never reports `repeat` (Windows sets
  bit 30 on every `WM_KEYUP`); `VK_*` are `u16`. Two extra AC-3 tests:
  `altgr_detection_needs_the_same_time_and_sides`, `reset_ends_altgr`.
- 2026-12-03 — models: constants, `KeyMessage`, `Utf16Joiner`,
  `KeyboardState`, `PointerState` and the decoder signatures in
  `decode.rs` (bodies `todo!()`); the four `Simulated` variants with a
  `todo!()` arm in `simulate`; `WINDOWS_WHEEL_UNITS_PER_NOTCH` in
  `backend.rs`. Linux workspace builds; the Windows-only `platform.rs`
  change is checked by the Windows CI job (no Windows target here).
  Next: behaviour (decoder bodies, `simulate` posting, `window.rs`
  wiring as in *Window-thread wiring*).
- 2026-12-03 — behaviour: decoder bodies (pure tests green on Linux),
  `simulate` posts the four input messages, `window.rs` handles keys,
  text, `WM_POINTER*`, the wheel and `WM_KILLFOCUS` through a new
  `FromWindow::Input`. UNATTENDED CHOICE: `WM_POINTERWHEEL`/
  `WM_POINTERHWHEEL` (0x024E/0x024F, what the wheel becomes once
  `EnableMouseInPointer` is on) are decoded as `WM_MOUSEWHEEL`/
  `WM_MOUSEHWHEEL` (same high-word delta). UNATTENDED CHOICE: only the
  sys-key messages of F4 go on to `DefWindowProc`; other Alt keys and
  `WM_SYSCHAR` return 0 (no menu mode, no beep). The Windows-only code
  is not compiled here (no Windows target): the Windows CI job checks it.
  Next: quality.
- 2026-12-03 — quality: `scripts/check.sh` green, including the
  `clippy-windows` gate (the Windows target is installed, so the
  Windows-only code is linted here after all). Fixes: `AltGr` doc
  backticks, `cast_signed()` for the signed words, `FromWindow` drops
  `Eq` (`RawEvent` holds `f32`), `KeyboardState` allows
  `struct_excessive_bools`; test helpers only lint-fixed (`if let`
  instead of wildcard arms, `unnecessary_wraps` allowed on
  `key_event`), no assertion changed. Owner: run the Windows CI job /
  a manual Windows check of keys, AltGr, touchpad wheel and pen.
- 2026-12-03 — fix: the first Windows CI run of this branch (47111167424,
  head `f1af8cd`) failed
  `win32_simulated_mouse_buttons_and_motion_reach_poll` with no pointer
  events. `Simulated::Pointer` now posts a private `WM_APP_POINTER` that
  the window procedure handles as a `WM_POINTERUPDATE`; no assertion
  changed. CI run 47113413961 (head `98fae12`): windows, gates and msrv
  green; coverage red on the baseline, left to the integrator. A real
  mouse on Windows stays a manual check.
