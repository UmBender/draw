---
id: T236
title: Android soft keyboard and TeX accessory bar
status: review
wave: 106
branch: task/T236-android-soft-keyboard-and-tex-bar
depends_on: [T229, T231]
adrs: [ADR-T236-1]
feature: ""
tutorial: ""
tags: [task, android, input, ime, tex]
---

# T236 Android soft keyboard and TeX accessory bar

## Goal

Selecting the Text tool and tapping the canvas (or an existing text block, shape, or grid cell) on Android automatically opens the soft keyboard (IME), routes typed text and editing keys into `draw`'s text-edit mode, keeps the edited block visible above the keyboard, and displays the `48 dp` TeX & text-edit accessory bar from `K1` in [[Tablet interaction proposal]].

## Feedback from device testing (2026-12-21, Lenovo Tab M11)

- Tapping the Text tool and tapping on the canvas enters text-edit mode, but Android's on-screen keyboard does not open because `NativeActivity` does not invoke `InputMethodManager` automatically.
- Implements `K1` ("On-screen keyboard integration and TeX formula accessory bar") from [[Tablet interaction proposal]] and matches the IME accessory bar in [tablet-prototype.html](../proposals/tablet-prototype.html).

## Spec (draft)

- **AC-1 (IME architecture ADR)** — Record `ADR-T236-1` specifying the minimal zero-AndroidX Java/JNI `InputMethodManager` + `WindowInsets.Type.ime()` bridge (e.g. a thin `DrawActivity extends NativeActivity` in `packaging/android/` with zero external dependencies), how text-edit enter/exit requests show/hide the IME, and how committed UTF-8 text / backspace / enter / escape map into `RawEvent` / `InputEvent`.
- **AC-2 (Platform IME contract & host-testable state)** — Extend `Platform` (default no-op on desktop) and `AndroidPlatform` with `set_ime_visible(bool)` and `ime_inset_bottom_dp() -> f32` (plus pure IME text-commit / backspace / enter decoding in `crates/draw-sys/src/android/`), unit-tested on Linux.
- **AC-3 (Automatic show/hide on text-edit mode)** — In `src/shell/app.rs`, entering `Editor::text_edit().is_some()` calls `platform.set_ime_visible(true)` and leaving text-edit mode calls `platform.set_ime_visible(false)`; tapping with the Text tool on Android opens the soft keyboard reliably.
- **AC-4 (Android JNI / `InputMethodManager` bridge & IME inset)** — Add the thin zero-dependency `NativeActivity` Java bridge in `packaging/android/` and JNI hooks in `crates/draw-sys/src/android/` to show/hide the soft keyboard, forward committed Unicode characters (including Portuguese accents and Gboard/ZUI 17 commits) and Backspace/Enter into the event queue, and report live `WindowInsets.Type.ime()` bottom height.
- **AC-5 (TeX & text-edit accessory bar above the IME)** — Render and route a `48 dp` accessory bar docked above `ime_inset_bottom_dp` (and previewable on desktop with `--tablet-ui` whenever text-edit mode is active) with: `$`, `$$`, `\`, `{ }`, `^`, `_`, `\frac{}{}`, `\sum`, `\int`, `αβ` Greek/symbol popover, `A−` / `A+` text size, `Paste`, `Cancel`, and **Done** — plus automatic viewport shift when the active text block would be covered by the IME + bar.
- **AC-6 (Quality gates & desktop isolation)** — All host unit tests, `scripts/check.sh`, and `scripts/android.sh check` stay green; zero external Rust or Maven/AndroidX dependencies; desktop Linux and Windows typing behaviour is unchanged.

### Contract and tests

Design: [[ADR-T236-1 Android IME bridge and TeX accessory bar]]. This section
refines the draft above and wins where they differ.

**`crates/draw-sys/src/android/ime.rs`** (new, pure; `pub mod ime;`)

- `enum ImeEvent { Commit(String), Compose(String), FinishComposing, Delete { before: u32, after: u32 }, Key { action: i32, keycode: i32, meta_state: i32 }, Inset { bottom_px: i32 } }`
- `struct ImeState` with `set_visible(bool) -> bool` (true on change),
  `visible()`, `restart()`, `apply(ImeEvent, &mut Vec<RawEvent>)`,
  `inset_bottom_dp(dpi_scale: f32) -> f32`. Deletes are capped at
  `MAX_IME_DELETE = 256` per event.
- `JNI_*` slot constants: `ExceptionClear` 17, `DeleteLocalRef` 23,
  `GetObjectClass` 31, `GetMethodID` 33, `CallVoidMethodA` 63,
  `GetStringLength` 164, `RegisterNatives` 215, `GetStringRegion` 220,
  `ExceptionCheck` 228; `JavaVM`: `AttachCurrentThread` 4,
  `DetachCurrentThread` 5.

**`AndroidPlatform`**: `push_ime(ImeEvent)`, plus the three `Platform` methods.

**`src/shell/tablet_ui.rs`**

- `TabletUiState` gains `ime_bottom_dp: u16` (rounded up; keeps `Eq`) and
  `tex_symbols_open: bool`.
- `enum TexKey { Dollar, DoubleDollar, Backslash, Braces, Caret, Underscore, Frac, Sum, Int, Symbols, SizeDown, SizeUp, Paste, Cancel, Done, Symbol(u8) }`;
  `struct TexControl { key, rect }`;
  `struct TexBarLayout { frame, controls, popover: Option<(Aabb, Vec<TexControl>)> }`.
- `layout_tex_bar(viewport, insets, &state, editor) -> Option<TexBarLayout>`,
  `tex_insert(key) -> Option<(&'static str, u8)>` (text, caret steps back).
- `TabletRoute` gains `TexInsert { text, back }` and `PasteClipboard`.
- Inserts: `$`; `$$` (back 1); `\`; `{}` (back 1); `^`; `_`; `\frac{}{}`
  (back 3); `\sum `; `\int `; symbols as `\alpha `, with the trailing space.
- Overflow order: `$$`, Paste, `A−` with `A+`, `\int`, `\sum`, `\frac`, `_`,
  `^`, `{ }`, `\`. `$`, `αβ`, Cancel and Done always stay in the row.

**`src/shell/app.rs`**: `struct ImeSync` with
`step(editing: bool, tapped: bool) -> Option<bool>`;
`text_lift_px(block: Aabb, caret_bottom: f32, safe_top: f32, bar_top: f32) -> f32`
(screen px, 16 px clearance, keeps the caret visible when the block is too
tall, `0` for non-finite input).

| AC | Tests |
|----|-------|
| AC-1 | `adr_t236_1_exists_and_records_ime_contract` (`android/mod.rs`) |
| AC-2 | `ime_commit_portuguese_accents_emits_chars_without_keys`, `ime_commit_newline_and_tab_emit_enter_and_tab_keys`, `ime_commit_control_chars_are_dropped`, `ime_compose_replaces_only_the_changed_tail`, `ime_commit_after_compose_does_not_duplicate_text`, `ime_restart_forgets_the_composition`, `ime_delete_emits_backspaces_then_deletes_and_is_capped`, `ime_events_while_hidden_are_ignored`, `ime_inset_converts_px_to_dp_and_sanitizes`, property `ime_compose_sequence_equals_final_commit` (`android/ime.rs`); `platform_ime_defaults_are_no_ops` (`platform.rs`); `android_platform_ime_events_and_inset_reach_the_platform` (`android/mod.rs`) |
| AC-3 | `ime_sync_shows_on_enter_and_hides_on_leave_once`, `ime_sync_tap_while_editing_shows_again`, `app_text_tool_tap_requests_ime_and_done_hides_it` (`app.rs`) |
| AC-4 | `jni_slots_match_the_jni_specification`, `android_manifest_launches_draw_activity`, `draw_activity_uses_only_stock_sdk_and_declares_natives` (`android/ime.rs`; the last two read the packaging files); then `scripts/android.sh check` and `build` |
| AC-5 | `tex_bar_hidden_without_open_text`, `tex_bar_sits_above_the_larger_of_safe_and_ime_inset`, `tex_bar_controls_meet_48dp_and_stay_inside_safe_insets`, `tex_bar_overflow_moves_keys_to_popover_and_keeps_done`, `tex_bar_keys_route_inserts_with_caret_steps`, `tex_bar_size_cancel_done_forward_edit_keys`, `tex_bar_symbols_popover_inserts_known_tex_commands`, `tex_bar_press_never_reaches_the_canvas` (`tablet_ui.rs`); `text_lift_clears_the_bar_and_keeps_the_caret_visible`, `app_lift_keeps_text_open_and_respects_manual_pan`, `app_tex_bar_frac_places_caret_in_the_numerator`, `app_tex_bar_paste_reads_the_platform_clipboard` (`app.rs`) |
| AC-6 | `app_desktop_mode_shows_no_tex_bar_and_never_lifts` (`app.rs`); `scripts/check.sh`, `scripts/android.sh check` |

**Manual checks (tablet):** the keyboard opens and closes with the Text tool;
`ã é ç` and TeX symbols type correctly on Gboard and the ZUI keyboard; the block
stays above the bar in both orientations.

## Out of scope

- System-wide clipboard on Android: Paste uses the app's own clipboard.

- Handwriting-to-TeX recognition (`K2`, rejected in [[Tablet interaction proposal]]).
- Rich pre-edit underline rendering for CJK composition (standard commit/replace text suffices for Latin + TeX).

## Files owned

- `packaging/android/app/src/main/AndroidManifest.xml`
- `packaging/android/app/src/main/java/` (thin zero-dep `DrawActivity` subclass of `NativeActivity`)
- `crates/draw-sys/src/platform.rs` (default IME methods)
- `crates/draw-sys/src/android/` (JNI / IME state & decoder)
- `src/shell/tablet_ui.rs` (TeX accessory bar layout & routing)
- `src/shell/app.rs` (text-edit IME show/hide sync & viewport lift)
- `docs/decisions/ADR-T236-1*.md`
- `docs/tasks/T236 Android soft keyboard and TeX accessory bar.md`

## Subtasks (one commit each)

- [x] spec — `docs(T236): specify Android soft keyboard and TeX bar criteria and ADR`
- [x] tests — `test(T236): add failing tests for IME state and TeX accessory bar`
- [x] models — `feat(T236): add IME platform methods and accessory bar models`
- [x] behaviour A, parts (1)-(2) — `feat(T236): implement Android IME bridge`
- [x] behaviour B, parts (3)-(4) — `feat(T236): implement TeX accessory bar and keyboard sync`
- [x] quality, with the APK build that compiles the Java — `chore(T236): pass clippy, rustfmt, and Android cross-check`
- [x] docs — `docs(T236): finalize task note and mark for review`

## Learning path

None (`feature: ""`, `tutorial: ""`): extends [[Touch interface]] and [[Text blocks]] / [[TeX formulas]] on Android.

## Log

- 2026-12-21 — Created task from live Lenovo Tab M11 testing feedback: tapping the Text tool must open the Android soft keyboard, plus the `K1` TeX accessory bar from `docs/proposals/Tablet interaction proposal.md`.
- 2026-12-22 — Spec refined and [[ADR-T236-1 Android IME bridge and TeX accessory bar]] added; branched from `task/T235-tablet-ui-icons-and-prototype-parity`.
- 2026-12-22 — UNATTENDED CHOICE: dismissing the keyboard keeps the text block open; tapping the canvas while editing shows it again.
- 2026-12-22 — UNATTENDED CHOICE: keys that do not fit the bar move into the `αβ` popover instead of scrolling (in 800 dp portrait only `$$` moves).
- 2026-12-22 — UNATTENDED CHOICE: `$$` puts the caret between the two signs, and the view is not moved back after the edit ends.
- 2026-12-22 — UNATTENDED CHOICE: Paste uses the app's internal Android clipboard; text from other apps needs a follow-up task.
- 2026-12-22 — Tests written. Neither crate's tests compile yet, because the T236 items do not exist; the test bodies have therefore not been type-checked or run. Fix a plain test mistake in the models or behaviour step and log it here.
- 2026-12-22 — UNATTENDED CHOICE: with the Text tool a one-finger press goes to the canvas like the pen, even with *finger draws* off. Today `TouchRouter` drops a one-finger tap, so a finger could never open a text block. Suggested change, in `process_android_motion_batches`: `set_finger_draws(shell.finger_draws || editor.tool() == Tool::Text)`. Two fingers still pan and zoom.
- 2026-12-22 — UNATTENDED CHOICE: an insert or paste from the bar calls `restart_ime()`, so the keyboard's next composition change does not delete the inserted text.
- 2026-12-22 — UNATTENDED CHOICE: each IME key is a press plus a release; `Inset` is applied even while the keyboard is hidden; slot constants are named `JNI_EXCEPTION_CLEAR`, …, `JNI_VM_ATTACH_CURRENT_THREAD`. `draw-sys` has no proptest, so the composition property uses a seeded generator.
- 2026-12-22 — Models added; all tests now compile. 29 T236 tests fail (13 in `draw-sys`, 8 in `tablet_ui.rs`, 8 in `app.rs`), and every other test in those modules passes. Left for the behaviour step, in this order: (1) `ImeState` bodies in `android/ime.rs`; (2) `DrawActivity.java`, the manifest and the JNI hooks in `native_entry` / `ffi.rs`; (3) `tex_insert`, `layout_tex_bar`, their routing in `route` / `hits_ui` and drawing in `draw`; (4) `ImeSync`, `text_lift_px`, and in `gather_input` the inset, show/hide, restart, paste, lift and Text-tool finger wiring. Search for `T236 behaviour` to find each `todo!()`.
- 2026-12-22 — Behaviour step in progress, parts (1) and (2) written: `ImeState`, `DrawActivity.java`, the manifest, `android/jni.rs` and the hooks in `native_entry`. UNATTENDED CHOICE: the T227 manifest test in `tests/android.rs` expected `android.app.NativeActivity`; it now expects `.DrawActivity`, as [[ADR-T236-1 Android IME bridge and TeX accessory bar]] requires. Left: parts (3) and (4), then `scripts/android.sh build`.
- 2026-12-22 — Quality step: rustfmt and clippy fixes only, no behaviour change. Three tests were reworded for clippy and one got a type annotation for the Windows target; what they check is the same. `scripts/check.sh`, `scripts/android.sh check` and `scripts/android.sh build` (debug APK, `DrawActivity.java` compiled) are green. Left: the docs step.
- 2026-12-22 — A first branch was created with a wrong name, `task/T236-android-soft-keyboard-and-tex-accessory-bar`. It has no commits of its own and is safe for the owner to delete (renaming was refused in the batch run).
- 2026-12-22 — Ready for review: `scripts/check.sh` is green. [[ADR-T236-1 Android IME bridge and TeX accessory bar]] stays `accepted`. No feature note or tutorial (`feature: ""`, `tutorial: ""`).
- 2026-12-22 — For the integrator: `tests/android.rs` is outside Files owned; its one-line manifest expectation was changed in the behaviour step (see above). [[Touch interface]] is also outside Files owned and was not edited: its *Limits* section still lists `K1` as deferred, which is no longer true, and it does not describe the keyboard, the TeX bar, or that a finger acts like the pen while the Text tool is active.
- 2026-12-22 — Manual checks pending on the Lenovo Tab M11, none done yet: the keyboard opens and closes with the Text tool; `ã é ç` and TeX symbols type correctly on Gboard and the ZUI keyboard; the block stays above the bar in both orientations. The bar can be previewed on desktop with `cargo run -- --tablet-ui` while editing a text block.
