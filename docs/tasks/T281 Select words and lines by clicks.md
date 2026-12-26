---
id: T281
title: Select words and lines by clicks
status: todo
wave: 146
branch: task/T281-select-words-and-lines-by-clicks
depends_on: [T280]
adrs: []
feature: "[[Text blocks]]"
tutorial: ""
tags: [task, text, shell]
---

# T281 Select words and lines by clicks

## Goal

A double click selects a word and a triple click a line.

## Known facts (2026-12-26)

- `TextEdit` (`crates/draw-core/src/core/tools/text.rs`) holds the text and one caret, a byte index on a `char` boundary. `Editor::text_key` routes the keys; `Editor::handle` routes `Char` and `Paste`; `src/shell/app.rs` draws the caret.
- The edited block shows its source, one monospaced cell per `char` (`text_layout::{line_col, caret_index, caret_from_point, caret_point}`).
- The core has no clock and no clipboard: the shell gives it both ([[ADR-0003 Headless core and thin shell]]).
- Editor snapshots write an open edit. A snapshot of an earlier build must still load, so a new field is optional ([[ADR-T74-1 Line-based editor snapshot format]]).
- An edit stays one undo step of the document once it is finished ([[ADR-T29-2 Text edit mode]]).
- An open edit can be a block, a shape or a grid cell; all of them behave the same.

## Spec

The spec step names the tests of each criterion and may split one; it may not drop one.

- **AC-1** — **Clicks.** In an open text a double click selects the word under the pointer, a triple click the line, and a fourth one starts again. Clicks count together within 400 ms and 8 px, with an injected clock in the tests.
- **AC-2** — **Dragging on.** Holding the last click and dragging extends by whole words or lines.
- **AC-3** — **First click.** A double click with the Text tool on a closed text opens it and selects the word. A pen or a finger counts the same, with the tap rules of the tablet.

## Out of scope

- A double click with another tool.

## Files owned

- `crates/draw-core/src/core/input.rs`, `crates/draw-core/src/core/tools/text.rs`, `crates/draw-core/src/core/editor.rs`
- `src/shell/app.rs`, `src/shell/input_map.rs`, `src/shell/touch.rs`

## Subtasks (one commit each)

- [ ] spec
- [ ] tests
- [ ] models
- [ ] behaviour
- [ ] quality
- [ ] docs

## Log

- 2026-12-26 — Planned. The owner asked for full text editing in text blocks.
