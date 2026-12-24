---
id: T276
title: Small pen dots
status: done
wave: 141
branch: fix/T276-small-pen-dots
depends_on: [T34, T35, T230]
adrs: ["[[ADR-T276-1 A pen on the screen gets a small tap slop]]"]
feature: "[[Drawing tools]]"
tutorial: ""
tags: [task, bug, pen, android]
---

# T276 Small pen dots

## Goal

A light tap of the pen dots an "i", and small marks are drawn as they are.

## Spec

- **AC-1** — A light dot has the chosen width, a light stroke stays thin: `pen::tests::{regression_t276_light_dot_has_the_chosen_width, light_stroke_longer_than_a_dot_stays_thin}`.
- **AC-2** — A ring 6 dp in radius is ink on Android, and a tap is still held: `tablet::tests::{regression_t276_small_ring_on_the_screen_is_drawn, on_screen_pen_still_holds_a_tap}`.

## Files owned

- `crates/draw-core/src/core/tools/pen.rs`
- `src/shell/tablet.rs`, `src/shell/app.rs` (`run_android`)

## Subtasks (one commit each)

- [x] spec
- [x] tests
- [x] behaviour
- [x] quality (no commit of its own: nothing left to change)
- [x] docs

## Log

- 2026-12-24 — Reported by the owner. No snapshot: the state before the tap is an empty editor.
- 2026-12-24 — All gates pass. The owner tried it on the tablet and approved it.
