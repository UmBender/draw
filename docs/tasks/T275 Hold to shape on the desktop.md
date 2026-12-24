---
id: T275
title: Hold to shape on the desktop
status: review
wave: 140
branch: task/T275-hold-to-shape-on-the-desktop
depends_on: [T230, T268]
adrs: ["[[ADR-T275-1 The shell times a pointer that rests at the end of a stroke]]"]
feature: "[[Drawing tools]]"
tutorial: ""
tags: [task, pen, desktop]
---

# T275 Hold to shape on the desktop

## Goal

With the mouse or a pen tablet, as on Android: draw, keep still at the end, and the
stroke becomes a line, a rectangle or an ellipse. Scribbling to erase works there too.

## Spec

- **AC-1** — The rest is timed: `hold::tests::{rest_at_the_end_is_due_once, a_stroke_that_is_no_shape_is_looked_at_once_per_rest, nothing_is_due_for_a_tap_a_lift_or_another_tool}`.
- **AC-2** — Through the input of the desktop a held line, box and circle become shapes, one undo gives the ink back, and a held squiggle goes on: `app::tests::held_mouse_stroke_becomes_a_shape`.
- **AC-3** — A mouse scribble erases what it covers: `app::tests::mouse_scribble_erases_on_the_desktop`.
- **AC-4** — The sleeping loop wakes for it: `app::tests::held_stroke_wakes_the_loop`, and by hand in the running app, since the end-to-end hooks keep the loop awake.
- **AC-5** — Hold and scribble work through the display server: end-to-end case `hold-to-shape`, with a new `wait <ms>` directive.

## Files owned

- `src/shell/hold.rs` (new), `src/shell/mod.rs`, `src/shell/app.rs`
- `src/shell/gpu_native.rs` (the lost wake, found on the way)
- `tests/e2e/hold-to-shape/` (new), `tests/e2e.rs`, `tests/e2e_windows.rs`, `tests/common/e2e.rs`
- `crates/draw-sys/src/win32/platform.rs` (`wake_within`)

## Subtasks (one commit each)

- [x] spec
- [x] tests
- [x] behaviour
- [x] quality
- [x] docs

## Log

- 2026-12-24 — Asked by the owner. The desktop build they run is of 2026-12-20, before [[T268 Scribble to erase]]: scribbling needs no new code, only a test through the desktop input and a new package.
- 2026-12-24 — Found by running the app without the end-to-end hooks: on Linux `Closing` did not pass `wake_within` on, so no timed wake ever worked there, neither for the autosave after a pause nor for a message whose time is over. Fixed, with `regression_t275_closing_passes_the_wake_on`; there is no snapshot, since the state is not at fault.
- 2026-12-24 — Checked on X11 with real pointer events and the sleeping loop: a line, a wobbly line and a box became shapes while the button was still down. Windows was only compiled.
- 2026-12-24 — With medium or high smoothing a loose scribble may stay as ink: smoothing shortens its sweeps. A dense one erases at every level.
