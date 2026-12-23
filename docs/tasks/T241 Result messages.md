---
id: T241
title: Result messages
status: todo
wave: 111
branch: task/T241-result-messages
depends_on: [T240]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T241 Result messages

## Goal

A short message at the bottom of the tablet screen says what an action did, with one button when there is something to do next: *Undo*, *Share* or *Try again*.

Idea `X3` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- `TouchOverlay::set_notice` already draws a gesture notice: extend or replace it, do not keep two systems.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **One message.** A message has a text, a kind (done or failed) and at most one action. A new one replaces the old one.
  *Test:* `shell::message::tests::new_message_replaces_the_old_one`
- **AC-2** — **Timing.** It goes away after 4 seconds, 8 when it has an action; a failure stays until it is tapped or replaced. The loop wakes once to hide it, with no animation.
  *Test:* `shell::message::tests::message_expires_once`
- **AC-3** — **Place.** It sits above the bottom safe inset, the keyboard and the TeX bar, and never over the dock, in landscape, portrait and split screen. The button is at least 48 dp.
  *Test:* `shell::tablet_ui::tests::message_layout_clears_the_dock_and_insets`
- **AC-4** — **Touch.** A tap on the button runs its action once; taps elsewhere on the message do not draw on the canvas.
  *Test:* `shell::tablet_ui::tests::message_action_routes_once`
- **AC-5** — **Uses.** These speak: a save that failed, clearing a page (with *Undo*), and the outcome of PNG and SVG exports. The desktop interface shows nothing new.
  *Test:* `shell::app::tests::clear_page_offers_undo`

## Out of scope

- Desktop messages.

## Files owned

- `src/shell/message.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/app.rs` (wiring)
- `src/shell/touch.rs` (notices)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T241): …`
- [ ] tests — `test(T241): …`
- [ ] models — `feat(T241): …`
- [ ] behaviour — `feat(T241): …`
- [ ] quality — `chore(T241): …`
- [ ] docs — `docs(T241): …`

## Learning path

Settled in the spec step.

## Log
