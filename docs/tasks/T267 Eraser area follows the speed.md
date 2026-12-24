---
id: T267
title: Eraser area follows the speed
status: done
wave: 137
branch: task/T267-eraser-area-follows-the-speed
depends_on: [T230]
adrs: [ADR-T267-1]
feature: "[[Editing tools]]"
tutorial: ""
tags: [task, eraser, ui]
---

# T267 Eraser area follows the speed

## Goal

The eraser has an area, shown as a circle at the tip of the pen, finger or mouse. While
erasing, the circle grows when the hand moves fast and shrinks when it slows down, as in
Nebo: slow for one thin line, fast to wipe a region. What is inside the circle is erased.

## Spec

See [[ADR-T267-1 The shell measures the speed of the eraser]].

- **AC-1** — The size follows the speed: `next_radius` stays within 6 and 40 px, grows
  towards a larger circle when fast, shrinks to 6 px when slow or still, and gives a usable
  size for any input, also non-finite.
  *Tests:* `core::tools::eraser::tests::{fast_motion_grows_the_radius, slow_motion_keeps_the_base_radius, stillness_shrinks_back_to_the_base, faster_motion_gives_a_larger_radius, next_radius_is_always_in_range}`
- **AC-2** — A remove drag erases every shape the circle touches, at any zoom, with no gap
  between two events. The size only counts for what comes after it: changing it erases
  nothing by itself.
  *Tests:* `core::tools::eraser::tests::{wide_radius_reaches_further, wide_fast_drag_leaves_no_gap, changing_the_radius_marks_nothing}`
- **AC-3** — Every press starts at 6 px, so a tap is as precise as before. A drag that
  clears fills (ADR-T21-2) stays at 6 px, because it acts on the point under the tip.
  *Tests:* `core::tools::eraser::tests::{press_starts_at_the_base_radius, clear_drag_keeps_the_base_radius}`
- **AC-4** — `Editor::eraser_area` gives the circle while erasing, also for a right drag
  with another tool, and while the eraser tool waits; nothing with another tool.
  *Test:* `core::editor::tests::eraser_area_is_known_while_erasing`
- **AC-5** — The shell sizes the circle from the motion of each turn, and asks for more
  turns only while the circle is larger than the base.
  *Tests:* `shell::eraser_pace::tests::{fast_drag_grows_and_rest_shrinks, idle_eraser_asks_for_no_turns, a_new_press_does_not_count_the_way_to_it}`
- **AC-6** — The circle is drawn at the tip with the radius that erases: while erasing
  everywhere; before the press when the pen hovers, and with the mouse on the desktop, but
  not over the toolbar or a menu, and not where a finger or pen was lifted on Android.
  *Tests:* `shell::eraser_pace::tests::{ring_has_the_radius_that_erases, ring_waits_for_the_mouse_on_the_canvas, ring_goes_when_a_touch_ends}`

## Out of scope

- Erasing part of a stroke: the eraser still removes whole shapes.
- A setting for the size, or to turn it off.

## Files owned

- `crates/draw-core/src/core/tools/eraser.rs`
- `crates/draw-core/src/core/editor.rs`
- `src/shell/eraser_pace.rs` (new), `src/shell/mod.rs` (module line)
- `src/shell/app.rs`
- `docs/features/Editing tools.md`, `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T267): …`
- [x] tests — `test(T267): …`
- [x] models — `feat(T267): …`
- [x] behaviour — `feat(T267): …`
- [x] quality — `chore(T267): …`
- [x] docs — `docs(T267): …`

## Learning path

No tutorial: a small addition to [[10 Selection, clipboard and fill]].

## Log

- 2026-12-24 — Spec written from a request of the owner.
- 2026-12-24 — Models and behaviour are one commit: the types are two constants and a
  small struct, of no use alone.
- 2026-12-24 — Quality: `scripts/check.sh` green with no code change, so no commit for it.
- 2026-12-24 — Docs: [[Editing tools]] and [[Touch interface]]; no tutorial. Status
  `review`. To check by hand on the tablet: the feel of the sizes and of the speed with the
  pen, and the circle under the pen's button and eraser end.
- 2026-12-24 — The owner tried it on the tablet and accepted the feel. Status `done`.
