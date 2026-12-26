---
id: T278
title: Select text in a block
status: ready
wave: 143
branch: task/T278-select-text-in-a-block
depends_on: [T277]
adrs: []
feature: "[[Text blocks]]"
tutorial: ""
tags: [task, text, core]
---

# T278 Select text in a block

## Goal

While a text is open, part of it can be selected with the keyboard and the pointer, and typing replaces it.

## Known facts (2026-12-26)

- `TextEdit` (`crates/draw-core/src/core/tools/text.rs`) holds the text and one caret, a byte index on a `char` boundary. `Editor::text_key` routes the keys; `Editor::handle` routes `Char` and `Paste`; `src/shell/app.rs` draws the caret.
- The edited block shows its source, one monospaced cell per `char` (`text_layout::{line_col, caret_index, caret_from_point, caret_point}`).
- The core has no clock and no clipboard: the shell gives it both ([[ADR-0003 Headless core and thin shell]]).
- Editor snapshots write an open edit. A snapshot of an earlier build must still load, so a new field is optional ([[ADR-T74-1 Line-based editor snapshot format]]).
- An edit stays one undo step of the document once it is finished ([[ADR-T29-2 Text edit mode]]).
- An open edit can be a block, a shape or a grid cell; all of them behave the same.

## Spec

The spec step names the tests of each criterion and may split one; it may not drop one.

- **AC-1** — **Keyboard.** `Shift` with the arrows, `Home` and `End` extends the selection from where it started; without `Shift` they move the caret, and `←` / `→` with a selection go to its start or end. `Ctrl+A` selects all.
- **AC-2** — **By word and to the ends.** `Ctrl+←` / `Ctrl+→` move by word, `Ctrl+Home` / `Ctrl+End` to the ends of the text, all of them also with `Shift`. A word is a run of letters, digits and `_`; accented and Greek letters count.
- **AC-3** — **Pointer.** A drag that starts inside the open text selects; `Shift` and a click extend to the click. A drag that leaves the block goes on selecting, and does not start a new block.
- **AC-4** — **Replacing.** Typing, `Enter`, `Tab` and a paste replace the selection; `Backspace` and `Delete` remove it. `Ctrl+Backspace` and `Ctrl+Delete` remove a word when nothing is selected. In a grid cell `Tab` and `Enter` still change cell.
- **AC-5** — **Seen.** The selection is a filled band behind the glyphs on each line, an empty line in it shows a short one, and the text stays readable on a filled shape. Nothing redraws while idle.
- **AC-6** — **Never broken.** Property test: after any sequence of keys, characters, drags and pastes, both ends of the selection are on `char` boundaries inside the text, and the text is what a simple model gives.

## Out of scope

- Cut and copy ([[T279 Cut and copy text in a block]]).
- Double click and touch handles ([[T281 Select words and lines by clicks]], [[T282 Select text by touch]]).

## Files owned

- `crates/draw-core/src/core/tools/text.rs`, `crates/draw-core/src/core/text_layout.rs`
- `crates/draw-core/src/core/editor.rs`
- `crates/draw-core/src/theme.rs` (colour of the band)
- `src/shell/app.rs` (drawing), `src/shell/render.rs`
- `tests/` (snapshots and goldens that change on purpose)

## Subtasks (one commit each)

- [ ] spec
- [ ] tests
- [ ] models
- [ ] behaviour
- [ ] quality
- [ ] docs

## Log

- 2026-12-26 — Planned. The owner asked for full text editing in text blocks.
