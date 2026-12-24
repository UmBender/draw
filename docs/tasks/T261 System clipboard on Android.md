---
id: T261
title: System clipboard on Android
status: ready
wave: 131
branch: task/T261-system-clipboard-on-android
depends_on: [T259]
adrs: []
feature: ""
tutorial: ""
tags: [task, android, ui]
---

# T261 System clipboard on Android

## Goal

Copy and paste work between draw and the other apps, for text and images.

Idea `N2` of [[Tablet flows proposal]]; the decisions of the owner are there.
The screens to follow are in `docs/proposals/tablet-flows-prototype.html`
([[T238 Tablet flow prototype]]).

## Known facts (2026-12-22)

- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

The spec step may rename or add tests; it may not drop a criterion.

- **AC-1** — **Text.** *Copy* puts text in the clipboard of Android and *Paste* reads it.
  *Test:* `android::clipboard::tests::text_goes_both_ways`
- **AC-2** — **Read only on paste.** The clipboard is read only when *Paste* is tapped.
  *Test:* `shell::app::tests::clipboard_is_read_only_on_paste`
- **AC-3** — **Images.** *Copy image* uses the provider of [[T242 Files out of the app on Android]]; a pasted image is placed as in [[T259 Insert menu]].
  *Test:* `shell::insert_menu::tests::pasted_image_is_placed_like_an_inserted_one`

## Out of scope

- Anything the criteria do not name.

## Files owned

- `crates/draw-sys/src/platform.rs`
- `crates/draw-sys/src/android/`
- `packaging/android/app/src/main/java/io/github/umbender/draw/`
- `tests/android.rs`
- `src/shell/insert_menu.rs`
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [ ] spec — `docs(T261): …`
- [ ] tests — `test(T261): …`
- [ ] models — `feat(T261): …`
- [ ] behaviour — `feat(T261): …`
- [ ] quality — `chore(T261): …`
- [ ] docs — `docs(T261): …`

## Learning path

Settled in the spec step.

## Log
