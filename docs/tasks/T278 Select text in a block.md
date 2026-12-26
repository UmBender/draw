---
id: T278
title: Select text in a block
status: review
wave: 143
branch: task/T278-select-text-in-a-block
depends_on: [T277]
adrs: ["[[ADR-T278-1 The selection of an open text is a fixed end beside the caret]]"]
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

Tests live in the `mod tests` of the file named in brackets: [text] is `tools/text.rs`, [layout]
`text_layout.rs`, [editor] `editor.rs`, [gesture] `machine/gesture/tests.rs`, [theme] `theme.rs`,
[app] `src/shell/app.rs`.

- **AC-1** — **Keyboard.** `Shift` with the arrows, `Home` and `End` extends the selection from where it started; without `Shift` they move the caret, and `←` / `→` with a selection go to its start or end. `Ctrl+A` selects all.
  - [text] `go_with_extend_keeps_the_fixed_end`, `go_back_to_the_fixed_end_selects_nothing`, `go_left_and_right_with_a_selection_go_to_its_ends`, `go_up_and_down_with_a_selection_move_from_the_caret`, `select_all_puts_the_caret_at_the_end`
  - [editor] `text_shift_keys_extend_the_selection`, `text_ctrl_a_selects_the_text_not_the_shapes`
- **AC-2** — **By word and to the ends.** `Ctrl+←` / `Ctrl+→` move by word, `Ctrl+Home` / `Ctrl+End` to the ends of the text, all of them also with `Shift`. A word is a run of letters, digits and `_`; accented and Greek letters count.
  - [layout] `word_start_before_skips_to_the_start_of_a_word`, `word_end_after_skips_to_the_end_of_a_word`, `word_moves_count_accented_and_greek_letters`
  - [editor] `text_ctrl_keys_move_by_word_and_to_the_ends`, `text_ctrl_shift_keys_extend_by_word_and_to_the_ends`
- **AC-3** — **Pointer.** A drag that starts inside the open text selects; `Shift` and a click extend to the click. A drag that leaves the block goes on selecting, and does not start a new block.
  - [editor] `text_drag_selects_with_the_text_and_select_tools`, `text_shift_click_extends_and_a_click_clears`, `text_drag_out_of_the_block_goes_on_selecting`, `text_closed_during_a_drag_ends_the_drag`, `text_cancelled_drag_keeps_the_text_and_selection`, `text_drag_selects_in_a_shape_and_a_cell`
  - [gesture] `select_text_gesture_has_no_tool_and_yields_like_a_press`
- **AC-4** — **Replacing.** Typing, `Enter`, `Tab` and a paste replace the selection; `Backspace` and `Delete` remove it. `Ctrl+Backspace` and `Ctrl+Delete` remove a word when nothing is selected. In a grid cell `Tab` and `Enter` still change cell.
  - [text] `edits_replace_the_selection`, `backspace_and_delete_remove_only_the_selection`, `empty_paste_keeps_the_selection`, `delete_word_removes_to_the_word_bound`
  - [editor] `text_keys_replace_and_remove_the_selection`, `text_ctrl_backspace_and_delete_remove_a_word`, `text_tab_and_enter_in_a_cell_ignore_the_selection`
- **AC-5** — **Seen.** The selection is a filled band behind the glyphs on each line, an empty line in it shows a short one, and the text stays readable on a filled shape. Nothing redraws while idle.
  - [layout] `selection_bands_cover_the_selected_cells`, `selection_bands_show_half_a_cell_for_a_line_break`, `selection_bands_of_an_empty_range_are_none`
  - [theme] `text_selection_keeps_text_readable`
  - [app] `open_text_selection_is_drawn_before_the_glyphs`
  - [editor] `text_selection_without_a_change_asks_for_no_redraw`
- **AC-6** — **Never broken.** Property test: after any sequence of keys, characters, drags and pastes, both ends of the selection are on `char` boundaries inside the text, and the text is what a simple model gives.
  - [text] `edit_random_operations_match_a_simple_model` (the model is a `Vec<char>` and two `char` indices)
  - [editor] `text_random_input_keeps_the_selection_in_the_text`
- **AC-7** — **Snapshots.** An open selection and a drag in progress survive a snapshot; a snapshot without a selection is written as before; an end off a `char` boundary is refused ([[ADR-T278-1 The selection of an open text is a fixed end beside the caret]]).
  - [editor] `snapshot_round_trips_a_text_selection_and_its_drag`, `snapshot_without_a_text_selection_has_the_old_record`, `snapshot_with_a_bad_selection_end_is_refused`

### Types and signatures

`crates/draw-core/src/core/text_layout.rs`

```rust
/// A letter, a digit or `_`: `char::is_alphanumeric` or `'_'`.
fn is_word(ch: char) -> bool;
/// Both snap `index` with `floor_boundary` first.
pub fn word_start_before(text: &str, index: usize) -> usize;
pub fn word_end_after(text: &str, index: usize) -> usize;
/// World boxes, top line first.
pub fn selection_bands(origin: Vec2, text: &str, size: f32, range: Range<usize>) -> Vec<Aabb>;
```

- `word_start_before` skips the other characters backwards, then the word; `word_end_after` the
  same forwards. A line break is one of the other characters. With no word on that side they
  return `0` and `text.len()`.
- `selection_bands` gives one box for each line with something selected: from the first to the
  last selected column, `line_height(size)` tall, half a cell wider when the line break of that
  line is selected. A line where only column 0 is reached has no box. An empty or reversed range
  gives none.

`crates/draw-core/src/core/tools/text.rs`

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaretMove {
    Left, Right, WordLeft, WordRight, Up, Down, LineStart, LineEnd, TextStart, TextEnd,
}

// TextEdit, new private field after `caret`:
fixed: usize, // the end of the selection that does not move; equal to `caret` for none

pub fn selection(&self) -> Option<Range<usize>>; // ordered; None when empty
pub fn selection_bands(&self) -> Vec<Aabb>;      // placed as the glyphs, also in a host
pub fn go(&mut self, to: CaretMove, extend: bool) -> bool;
pub fn select_all(&mut self) -> bool;            // fixed 0, caret at the end
pub fn extend_to(&mut self, p: Vec2) -> bool;    // the caret only
pub fn delete_word(&mut self, forward: bool) -> bool;
```

- `go`, `select_all` and `extend_to` return whether `caret` or `fixed` changed. Clearing a
  selection counts, so `↑` on the first line with a selection returns `true`.
- `go` without `extend` sets `fixed` to the new caret. `Left` / `Right` with a selection go to its
  start / end and no further; every other move starts from the caret.
- `left`, `right`, `up`, `down`, `home` and `end` stay, as `go(…, false)`. `set_caret` and
  `set_caret_at` clear the selection. `new`, `open` and `open_in` start with none.
- `insert`, `tab` and `paste` remove the selection first. A paste with nothing left after
  `clean_paste` changes nothing and returns `false`. `backspace`, `delete` and `delete_word`
  remove only the selection when there is one. After every edit `fixed == caret`.
  `step_size` keeps the selection.

`crates/draw-core/src/machine/gesture/mod.rs`

- `Gesture::SelectText(Press)`, built by `pub fn select_text(button: PointerButton) -> Self` with
  `Stage::Down`. `press` and `press_mut` give its press, `tool` gives `None`, `active` gives
  `ActiveGesture::Tool(Tool::Text)`.

`crates/draw-core/src/core/editor.rs`

- `pointer_down`, left press inside the open text: `extend_to` with `mods.shift`, else
  `set_caret_at`; then the gesture is `select_text(button)`; returns `true`. The other modifiers
  do nothing. The press that opens a text is still a `Gesture::Text`, and its drag does not select.
- `pointer_move` with `SelectText`: `moved()`, then `extend_to` the world point; returns what
  `extend_to` returns. `pointer_up` with its button: `extend_to`, drop the gesture, return `true`
  (the outline of the selected shape comes back).
- `finish_text` and `cancel_text` drop a `SelectText` gesture, so the rest of the drag does
  nothing. `apply` commits an open text before a command, so it needs one more case before that:
  `Command::Cancel` with a `SelectText` gesture returns `cancel_gesture()` and leaves the text
  open. Without that gesture it commits the text, as today.
- `text_key` looks only at `ctrl` and `shift` for the moves (`Alt` is ignored, as today).
  `extend` is `mods.shift`. With `ctrl`: `←` `→` by word, `Home` `End` to the ends, `Backspace`
  and `Delete` call `delete_word`; `↑` and `↓` are the same as without it. `Ctrl+A` alone
  (no `Shift`, no `Alt`) is `select_all`.

Snapshots: the `text` record ends with `<resized>`, then `<fixed>` only when something is
selected. The gesture record is `select-text <button> <fresh>`. A bad `<fixed>` is refused with
`selection end <n> is not on a character boundary`.

`crates/draw-core/src/theme.rs`

- `TEXT_SELECTION_FILL: u32 = 0x2d4f67`, `TEXT_SELECTION_ALPHA: u8 = 160` on the canvas and
  `TEXT_SELECTION_ON_FILL_ALPHA: u8 = 63` on a filled shape or cell. For each palette colour, the
  text on the band has a contrast of at least 3:1 (`TEXT_ON_FILL` on a filled shape), and the band
  against what is under it at least 1.2:1.

`src/shell/render.rs` and `src/shell/app.rs`

- `RenderCtx::draw_text_selection(&mut self, bands: &[Aabb], camera: &Camera, on_fill: bool)`:
  one filled rectangle for each band, nothing for an empty slice.
- `draw_overlay` calls it just before `draw_source_preview` of the open text.

## Out of scope

- Cut and copy ([[T279 Cut and copy text in a block]]).
- Double click and touch handles ([[T281 Select words and lines by clicks]], [[T282 Select text by touch]]).

## Files owned

- `crates/draw-core/src/core/tools/text.rs`, `crates/draw-core/src/core/text_layout.rs`
- `crates/draw-core/src/core/editor.rs`
- `crates/draw-core/src/theme.rs` (colour of the band)
- `src/shell/app.rs` (drawing), `src/shell/render.rs`
- `tests/` (snapshots and goldens that change on purpose)
- `crates/draw-core/src/machine/gesture/mod.rs` and its `tests.rs` (the new gesture, see *Log*)

## Subtasks (one commit each)

- [x] spec
- [x] tests
- [x] models
- [x] behaviour
- [x] quality
- [x] docs

## Log

- 2026-12-26 — Planned. The owner asked for full text editing in text blocks.
- 2026-12-26 — Spec written. AC-7 (snapshots) added from the known facts.
- 2026-12-26 — UNATTENDED CHOICE: the defaults of the plan are used as they are: a fixed end beside the caret, `↑` and `↓` from the caret, a click without `Shift` clears, word moves to the start leftwards and to the end rightwards, half a cell for a line break, the marquee fill colour, drags with the Text and the Select tool.
- 2026-12-26 — UNATTENDED CHOICE: a drag is a gesture of its own, `Gesture::SelectText` (ADR-T278-1). *Files owned* is widened by the gesture module, where the type is defined.
- 2026-12-26 — UNATTENDED CHOICE: the band is stronger on the canvas (opacity 160) than on a filled shape (63), because the glyphs are light on one and dark on the other.
- 2026-12-26 — UNATTENDED CHOICE: the drag of the press that opens a text does not select.
- 2026-12-26 — Tests written; they do not compile until the models step adds the types. The tests of [editor] are in `mod tests::text_selection`. Two rules of the spec made exact: `Command::Cancel` during a drag, and the message for a bad selection end.
- 2026-12-26 — Manual check for the owner: the look of the band on the canvas and on a filled shape.
- 2026-12-26 — Behaviour written. `tests/fuzz.rs` contradicted the rule that `Cancel` during a selection drag keeps the text open: its two set-ups closed the text with one `Cancel`. They now send a second one if a text is still open (`close_open_text`); no assertion changed. The proptest seed that run added is kept in a stash named `batch-T278-2026-12-26`.
- 2026-12-26 — Docs: the feature note, the cheat sheet and the site page list the selection keys. No tutorial. `scripts/check.sh` and `scripts/android.sh check` pass.
