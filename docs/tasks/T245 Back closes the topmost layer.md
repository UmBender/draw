---
id: T245
title: Back closes the topmost layer
status: todo
wave: 115
branch: task/T245-back-closes-the-topmost-layer
depends_on: [T244]
adrs: []
feature: ""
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

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Reaches draw.** `AKEYCODE_BACK` becomes one back request on `Platform`, on release, not when cancelled; it is never typed or drawn.
  *Test:* `android::keymap::tests::back_is_a_request_not_a_key`
- **AC-2** — **Order.** Keyboard or text edit, sub-menu, menu or palette, message with a choice, selection, canvas. One Back closes one layer.
  *Test:* `shell::back::tests::back_closes_one_layer_at_a_time`
- **AC-3** — **Text is kept.** Back during a text edit commits the text, as tapping outside does.
  *Test:* `shell::back::tests::back_commits_the_text`
- **AC-4** — **Leaving.** On the bare canvas the app goes to the background (`moveTaskToBack`) with the drawing saved.
  *Test:* `shell::back::tests::back_on_the_canvas_saves_and_leaves`
- **AC-5** — **Gesture.** A Back gesture in the middle of a stroke cancels nothing already drawn and opens nothing.
  *Test:* `shell::back::tests::back_during_a_gesture_is_ignored`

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

- [ ] spec — `docs(T245): …`
- [ ] tests — `test(T245): …`
- [ ] models — `feat(T245): …`
- [ ] behaviour — `feat(T245): …`
- [ ] quality — `chore(T245): …`
- [ ] docs — `docs(T245): …`

## Learning path

Settled in the spec step.

## Log
