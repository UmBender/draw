---
id: T282
title: Select text by touch
status: todo
wave: 147
branch: task/T282-select-text-by-touch
depends_on: [T281]
adrs: []
feature: "[[Text blocks]]"
tutorial: ""
tags: [task, text, android, ui]
---

# T282 Select text by touch

## Goal

On the tablet the selection has handles and a small bar with its commands.

## Known facts (2026-12-26)

- `TextEdit` (`crates/draw-core/src/core/tools/text.rs`) holds the text and one caret, a byte index on a `char` boundary. `Editor::text_key` routes the keys; `Editor::handle` routes `Char` and `Paste`; `src/shell/app.rs` draws the caret.
- The edited block shows its source, one monospaced cell per `char` (`text_layout::{line_col, caret_index, caret_from_point, caret_point}`).
- The core has no clock and no clipboard: the shell gives it both ([[ADR-0003 Headless core and thin shell]]).
- Editor snapshots write an open edit. A snapshot of an earlier build must still load, so a new field is optional ([[ADR-T74-1 Line-based editor snapshot format]]).
- An edit stays one undo step of the document once it is finished ([[ADR-T29-2 Text edit mode]]).
- An open edit can be a block, a shape or a grid cell; all of them behave the same.

## Spec

The spec step names the tests of each criterion and may split one; it may not drop one.

- **AC-1** — **Handles.** In the tablet interface a selection has a handle at each end, 48 dp to touch, that a finger or the pen drags; crossing them swaps the ends.
- **AC-2** — **Bar.** Over the selection, or under it when there is no room: *Cut*, *Copy*, *Paste*, *Select all*. With nothing selected, a tap on the caret shows *Paste* and *Select all*. It stays inside the safe area, above the soft keyboard and off the TeX bar.
- **AC-3** — **Soft keyboard.** A letter, a suggestion or a deletion of the soft keyboard replaces the selection, and the composing text is not doubled.
- **AC-4** — **Back.** Back closes the bar and the selection before the text, one layer at a time.
- **AC-5** — **Desktop.** Without the tablet interface nothing new is drawn.

## Out of scope

- The magnifier of Android.

## Files owned

- `src/shell/tablet_ui.rs`, `src/shell/back.rs`, `src/shell/app.rs`
- `src/shell/text_selection.rs` (new), `src/shell/mod.rs`
- `crates/draw-sys/src/android/ime.rs`

## Subtasks (one commit each)

- [ ] spec
- [ ] tests
- [ ] models
- [ ] behaviour
- [ ] quality
- [ ] docs

## Log

- 2026-12-26 — Planned. The owner asked for full text editing in text blocks.
