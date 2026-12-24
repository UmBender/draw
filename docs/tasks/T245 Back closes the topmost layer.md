---
id: T245
title: Back closes the topmost layer
status: review
wave: 115
branch: task/T245-back-closes-the-topmost-layer
depends_on: [T244]
adrs: []
feature: "[[Touch interface]]"
tutorial: ""
tags: [task, android, ui]
---

# T245 Back closes the topmost layer

## Goal

Android's Back key and gesture close what is on top: the keyboard, then a menu, then the selection. On the bare canvas Back leaves draw without closing the drawing.

Idea `H1` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Today the key is consumed by the input queue and dropped.
- Use the key event; predictive back (`OnBackInvokedCallback`) stays off in the manifest.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

`km` is `android::keymap::tests` and `an` is `android::tests` (both in `draw-sys`), `pf` is `platform::tests`, `bk` is `shell::back::tests`, `app` is `shell::app::tests`, `ta` is `tests/android.rs`.

- **AC-1** — **Reaches draw.** `AKEYCODE_BACK` becomes one back request on `Platform`, on release, not when cancelled; it is never typed or drawn.
  *Tests:* `km::back_is_a_request_not_a_key` — down then up is one request; down alone, repeats, an up without its down and a cancelled up are none; `decode_key_event` gives no event for Back; another key is not taken;
  `an::android_platform_hands_back_over_once_per_press` — two presses give `take_back` true, true, false, and `poll` gives no event;
  `pf::platform_back_defaults_are_no_ops`
- **AC-2** — **Order.** Keyboard or text edit, sub-menu, menu or palette, message with a choice, selection, canvas. One Back closes one layer.
  *Tests:* `bk::back_closes_one_layer_at_a_time` — sub-menu, dock popover, message with a button and selection all open: each Back closes the next one and leaves the others, then `Leave`;
  `bk::back_closes_the_palette_and_the_sheet`; `bk::back_drops_the_choice_of_a_message` — the action does not run;
  `bk::a_message_without_a_choice_is_no_layer`; `bk::two_backs_in_one_turn_close_two_layers`
- **AC-3** — **Text is kept.** Back during a text edit commits the text, as tapping outside does.
  *Tests:* `bk::back_commits_the_text` — the text is in the document, and an open sub-menu is still open;
  `app::back_during_text_hides_the_keyboard_in_the_same_turn`
- **AC-4** — **Leaving.** On the bare canvas the app goes to the background (`moveTaskToBack`) with the drawing saved.
  *Tests:* `bk::back_on_the_canvas_saves_and_leaves` — a fake platform reads the file inside `leave` and finds the last change;
  `bk::leaving_without_a_store_still_leaves`; `app::loop_serves_back_and_leaves` — source check of the wiring below;
  `ta::android_back_moves_the_task_to_the_background`
- **AC-5** — **Gesture.** A Back gesture in the middle of a stroke cancels nothing already drawn and opens nothing.
  *Tests:* `bk::back_during_a_gesture_is_ignored` — stroke in progress, dock grip dragged, finger on the interface: `Ignored`, nothing changes, and the stroke can still be finished;
  `app::back_after_a_cancelled_touch_is_served` — a cancelled touch and a Back in the same turn: the Back counts

### `crates/draw-sys/src/android/keymap.rs`

```rust
pub const AKEYCODE_BACK: i32 = 4;
pub const AKEY_EVENT_FLAG_CANCELED: i32 = 0x20;

/// Turns the Back key into requests (T245).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BackKey { held: bool, requests: u32 }
impl BackKey {
    /// Takes a key event. True when it is Back, which must not be decoded.
    pub fn apply(&mut self, action: i32, keycode: i32, flags: i32) -> bool;
    /// True once for each request, oldest first.
    pub fn take(&mut self) -> bool;
}
```

- A down sets `held`. An up clears it, and adds a request (saturating) when it was held and `flags` has no `AKEY_EVENT_FLAG_CANCELED`.
- `decode_key_event` pushes nothing for `AKEYCODE_BACK`, so Back sent by a soft keyboard's connection is dropped too.

### `Platform` and the rest of `draw-sys`

```rust
/// True once for each Back the user pressed; false on desktop platforms.
fn take_back(&mut self) -> bool { false }
/// Sends the app to the background, still running; does nothing on desktop platforms.
fn leave(&mut self) {}
```

- `AndroidPlatform` gains `back: BackKey`. `take_back` is `self.back.take()`. `push_key` keeps its signature: it calls `back.apply(action, keycode, 0)` first and returns when that is true.
- `ffi.rs`: load `AKeyEvent_getFlags` (`key_event_get_flags`). `drain_input_queue` gains the parameter `back: &mut BackKey` and decodes a key only when `back.apply(..)` is false. The event stays handled (1), or the system would close the activity.
- `jni.rs`: method `leave`, signature `()V`, called as `restart_ime` is. `AndroidPlatform::leave` calls it.
- `DrawActivity.java`: `void leave() { runOnUiThread(() -> moveTaskToBack(true)); }`. No `OnBackInvokedCallback`, and no `enableOnBackInvokedCallback="true"` in the manifest (off by default for `targetSdk` 35, so the manifest does not change).

### `src/shell/back.rs` (new, no GPU)

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackLayer { Gesture, Text, SubMenu, Menu, Message, Selection, Canvas }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackOutcome { Ignored, Closed, Leave }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BackTurn { pub dirty: bool, pub leave: bool }

/// What one Back would act on. `touching`: a finger is down on the interface.
pub fn topmost(editor: &Editor, shell: &TabletShell, touching: bool) -> BackLayer;
/// Serves one Back.
pub fn back(editor: &mut Editor, shell: &mut TabletShell, touching: bool,
    effects: &mut Vec<Effect>) -> BackOutcome;
/// Serves every Back that waits; after `Leave` the rest are taken and dropped.
pub fn serve<P: Platform>(platform: &mut P, editor: &mut Editor, shell: &mut TabletShell,
    touching: bool, effects: &mut Vec<Effect>) -> BackTurn;
/// Flushes the drawing, then `Platform::leave`.
pub fn leave<P: Platform>(platform: &mut P, store: &mut Option<DrawingStore>, editor: &Editor);
```

`topmost` checks in this order:

| Layer | When | What Back does |
|-------|------|----------------|
| `Gesture` | `editor.active_gesture()` is some, `shell.ui.dragging_grip`, or `touching` | nothing: `Ignored` |
| `Menu` | the palette or the shortcut sheet is open (they cover everything and take the keys) | Escape through `step_editor` |
| `Text` | `editor.text_edit()` is some | Escape through `step_editor`, which keeps the text |
| `SubMenu` | `shell.ui.selection_popover` is not `None` | sets it to `None` |
| `Menu` | `shell.ui.popover` is not `None` | sets it to `None` |
| `Message` | the message on the screen has an action | `shell.messages.tap(MessageTap::Action)`, dropping the answer |
| `Selection` | `editor.selection()` is not empty | `editor.apply(Command::Cancel)` |
| `Canvas` | nothing else | `Leave` |

- `back` calls `shell.messages.drop_stale(..)` first, as `dispatch_with_shell` does.
- `dirty` is true when at least one Back was `Closed`.

### `src/shell/app.rs`

- `step_editor` becomes `pub(crate)`.
- `Gathered` gains `leave: bool`. `gather_input` calls `back::serve` with `touching = state.ui_finger_id.is_some()`, after `process_android_motion_batches` (a Back gesture cancels its touch first) and before `sync_ime` (so the keyboard hides in the same turn). `dirty` and `had_input` take `BackTurn::dirty`.
- `run` calls `back::leave(&mut platform, &mut store, &editor)` right after `tick_store`, when `gathered.leave`.

## Out of scope

- The Drawings screen as a stop before leaving: [[T247 Drawings screen]].

## Files owned

- `src/shell/back.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/app.rs` (wiring)
- `src/shell/tablet_ui.rs`
- `crates/draw-sys/src/platform.rs`
- `crates/draw-sys/src/android/`
- `packaging/android/app/src/main/java/io/github/umbender/draw/`
- `tests/android.rs`
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T245): …`
- [x] tests — `test(T245): …`
- [x] models — `feat(T245): …`
- [x] behaviour — `feat(T245): …`
- [x] quality — `chore(T245): …`
- [x] docs — `docs(T245): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-23 — Spec written. No ADR: the key event and no predictive back were decided by the owner.
- 2026-12-23 — UNATTENDED CHOICE: when the soft keyboard is open, Android gives the first Back to the keyboard, which closes itself; draw does not see it and the text stays open. The next Back keeps the text and closes the block.
- 2026-12-23 — UNATTENDED CHOICE: the command palette and the shortcut sheet close before an open text, because they cover it. The `αβ` popover closes together with its text.
- 2026-12-23 — UNATTENDED CHOICE: a message without a button is no layer. Back on the canvas leaves draw while it is shown.
- 2026-12-23 — Tests written, red: they do not compile until the models step adds the types and signatures of the spec. Each Rust test was checked once against a throwaway implementation of the spec and passes, clippy included; `ta::android_back_moves_the_task_to_the_background` reads the Java, JNI and FFI sources and has only been seen failing. The throwaway code is in `git stash` (`batch-T245-2026-12-23`), covers no Java, JNI or FFI, and may be dropped.
- 2026-12-23 — UNATTENDED CHOICE: a release of Back without its press is ignored: the press went to the keyboard or to another window.
- 2026-12-23 — Behaviour done, tests green, `draw-sys` checks for `aarch64-linux-android`. Left for the quality step: clippy `too_many_lines` on `gather_input` in `src/shell/app.rs` (103/100). The Back gesture on a device was not tried.
- 2026-12-23 — Quality and docs done, `scripts/check.sh` green, status `review`. Manual check on the tablet: Back (key and gesture) with the keyboard open, with a menu open and on the canvas.
