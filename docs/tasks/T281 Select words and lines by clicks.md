---
id: T281
title: Select words and lines by clicks
status: done
wave: 146
branch: task/T281-select-words-and-lines-by-clicks
depends_on: [T280]
adrs: ["[[ADR-T281-1 The shell counts clicks and the gesture keeps what they select]]"]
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

Tests live in the `mod tests` of the file named in brackets: [layout] is `text_layout.rs`, [text]
`tools/text.rs`, [editor] `editor.rs` (in `mod tests::text_selection`), [gesture]
`machine/gesture/tests.rs`, [clicks] `src/shell/clicks.rs`, [app] `src/shell/app.rs`.

- **AC-1** — **Clicks.** In an open text a double click selects the word under the pointer, a triple click the line, and a fourth one starts again. Clicks count together within 400 ms and 8 px, with an injected clock in the tests.
  - [clicks] `presses_in_a_row_count_to_three_and_start_again`, `limits_of_time_and_distance_are_inclusive`, `leaving_the_place_ends_the_row`, `other_button_key_and_scroll_end_the_row`, `events_that_are_no_press_give_no_count`, `press_at_a_bad_position_is_a_first_click`
  - [layout] `char_from_point_is_the_cell_under_the_point`, `word_at_is_a_run_of_one_kind`, `word_at_a_line_break_or_the_end_is_empty`, `line_at_leaves_out_the_line_break`
  - [text] `press_at_selects_by_the_count`
  - [editor] `text_clicks_select_a_word_then_a_line`, `text_click_count_is_for_one_press`, `text_shift_click_ignores_the_count`
  - [app] `double_click_in_an_open_text_selects_the_word`
- **AC-2** — **Dragging on.** Holding the last click and dragging extends by whole words or lines, in both directions, and keeps the word or line of the press selected.
  - [text] `drag_to_extends_by_words_both_ways`, `drag_to_extends_by_lines_both_ways`, `drag_to_by_characters_is_extend_to`, `random_drags_select_whole_words_and_lines` (property test)
  - [editor] `text_double_click_drag_extends_by_words`, `text_release_of_a_double_click_keeps_the_word`
  - [gesture] `select_text_gesture_has_no_tool_and_yields_like_a_press` (extended: `moved` keeps the `SelectBy`)
- **AC-3** — **First click.** A double click with the Text tool on a closed text opens it and selects the word. A pen or a finger counts the same, with the tap rules of the tablet.
  - [editor] `text_double_click_opens_a_closed_text_and_selects`, `text_second_click_outside_the_open_box_stays_in_the_text`, `text_double_click_selects_in_a_shape_and_a_cell`, `text_double_click_on_the_empty_canvas_opens_one_block`
  - [app] `pen_and_finger_double_tap_select_the_word`, `taps_apart_by_time_or_place_are_single`
- **AC-4** — **Snapshots.** A drag by words or lines survives a snapshot, and a drag by characters is written as before ([[ADR-T281-1 The shell counts clicks and the gesture keeps what they select]]).
  - [editor] `snapshot_round_trips_a_drag_by_words_and_lines`, `snapshot_with_a_bad_select_unit_is_refused`

### Types and signatures

`crates/draw-core/src/core/text_layout.rs`

```rust
/// Byte index of the character whose cell holds world point `p`.
pub fn char_from_point(origin: Vec2, text: &str, size: f32, p: Vec2) -> usize;
/// Both snap `index` with `floor_boundary` first.
pub fn word_at(text: &str, index: usize) -> Range<usize>;
pub fn line_at(text: &str, index: usize) -> Range<usize>;
```

- `char_from_point` clamps the line as `caret_from_point` does, and takes the column with `floor`.
  Left of the line gives its first character, right of it its last; an empty line gives its start.
  The same guard as `caret_from_point` (`size <= 0`, `p` not finite) gives `0`.
- `word_at` is the longest run around the character at `index` with characters of one kind, inside
  its line. The kinds are: `is_word`; `char::is_whitespace`; any other. At a line break or at the
  end of the text it is the empty range `index..index`.
- `line_at` is the line that holds `index`, without its line break. An index at the line break
  belongs to the line before the break.

`crates/draw-core/src/core/tools/text.rs`

```rust
/// What a press in an open text selects, and its drag extends by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectBy {
    #[default]
    Char,
    Word(usize), // byte index of the pressed character
    Line(usize),
}

// TextEdit:
pub fn press_at(&mut self, p: Vec2, clicks: u8) -> SelectBy;
pub fn drag_to(&mut self, p: Vec2, by: SelectBy) -> bool; // whether an end changed
```

- `press_at`: with 2 clicks it selects `word_at`, with 3 `line_at`, of `char_from_point(p)`:
  `fixed` at the start, `caret` at the end, and returns `Word(at)` or `Line(at)` with that index.
  Any other count is `set_caret_at` and returns `Char`.
- `drag_to` with `Char` is `extend_to`. Otherwise `from` is the unit at the stored index and `to`
  the unit at `char_from_point(p)`. If `to.start < from.start`, then `fixed = from.end` and
  `caret = to.start`; else `fixed = from.start` and `caret = max(from.end, to.end)`.
- Both use `placed()`, and end the open run of undo steps with `end_run_if_moved`.

`crates/draw-core/src/machine/gesture/mod.rs`

- `Gesture::SelectText(Press, SelectBy)`, built by
  `pub fn select_text(button: PointerButton, by: SelectBy) -> Self`. `moved` keeps `by`.

`crates/draw-core/src/core/editor.rs`

- New private field `clicks: u8`, `1` at the start, and
  `pub fn set_clicks(&mut self, count: u8)`: the next press is the `count`-th of a row.
- `pointer_down` takes it first, for every button: `mem::replace(&mut self.clicks, 1)`.
- A left press that does not pan goes to the open text when it is inside its box, as today, **or**
  when the count is 2 or more: the click before it opened that text or was in it, and the box of
  the source can be smaller than what was clicked. With `mods.shift` it is `extend_to` and
  `SelectBy::Char`, whatever the count; else `press_at(world, clicks)`.
- `select_text_to` takes the `SelectBy` of the gesture and calls `drag_to`, for the moves and the
  release.
- Snapshot: `select-text <button> <fresh>`, then `word <at>` or `line <at>` unless the gesture is
  by characters. Another word there is refused with `unknown selection unit <word>`. An index past
  the text is accepted, because it is snapped when used. `clicks` is not written.

`src/shell/clicks.rs` (new; `pub mod clicks;` beside `hold` in `src/shell/mod.rs`)

```rust
pub const ROW_MAX_MS: u64 = 400;
pub const ROW_SLOP_PX: f32 = 8.0;

/// The left presses that follow each other in one place.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ClickRow { /* the last press: position, time, count */ }

impl ClickRow {
    /// The count of a left press, 1 to 3; `None` for every other event.
    pub fn observe(&mut self, event: &InputEvent, at_ms: u64, slop: f32) -> Option<u8>;
}
```

- A left press at most `ROW_MAX_MS` after the press before it (press to press, `saturating_sub`)
  and at most `slop` away from it is the next one: 1, 2, 3, 1, 2…. Any other left press is 1.
- The row ends with a `PointerMove` more than `slop` from the last press, a press of another
  button, a `KeyDown` or a `Scroll`. Every other event leaves it as it is.
- A left press at a position that is not finite gives 1 and ends the row.

`src/shell/app.rs`

- `InputState` gets `clicks: ClickRow`, `touch_clicks: ClickRow` and `started: Instant` (the origin
  of the milliseconds of `clicks`).
- `gather_input` calls `observe` beside `state.hold.observe`, with `ROW_SLOP_PX`.
  `process_android_motion_batches` calls it for each `TouchAction::Input(event)` of
  `handle_sample`, just before `apply_touch_action`, with `sample.time_ms` and
  `DEFAULT_TAP_SLOP_DP * safe_dpi`. A count goes to `editor.set_clicks` in both.
- `src/shell/touch.rs`, `src/shell/input_map.rs` and `core/input.rs` need no change.

## Out of scope

- A double click with another tool.

## Files owned

- `crates/draw-core/src/core/input.rs`, `crates/draw-core/src/core/tools/text.rs`, `crates/draw-core/src/core/editor.rs`
- `src/shell/app.rs`, `src/shell/input_map.rs`, `src/shell/touch.rs`
- `crates/draw-core/src/core/text_layout.rs`, `crates/draw-core/src/machine/gesture/mod.rs` and its `tests.rs`, `src/shell/clicks.rs` (new), `src/shell/mod.rs` (see *Log*)

## Subtasks (one commit each)

- [x] spec
- [x] tests
- [x] models
- [x] behaviour
- [x] quality
- [x] docs

## Log

- 2026-12-26 — Planned. The owner asked for full text editing in text blocks.
- 2026-12-26 — Spec written. AC-4 (snapshots) added from the known facts.
- 2026-12-26 — UNATTENDED CHOICE: the shell gives the count with `Editor::set_clicks`, not with a new or a larger input event (ADR-T281-1). *Files owned* is widened by the layout helpers, the gesture module and the new `clicks.rs` with its line in `mod.rs`.
- 2026-12-26 — UNATTENDED CHOICE: a double click on spaces or on symbols selects that run of spaces or symbols. A triple click leaves out the line break, so typing over a line does not join it with the next one.
- 2026-12-26 — UNATTENDED CHOICE: `Shift` and a click extend to the click whatever the count.
- 2026-12-26 — UNATTENDED CHOICE: a pen or a finger on the tablet has the 12 dp of its taps between two presses instead of 8 px, and the same 400 ms.
- 2026-12-26 — UNATTENDED CHOICE: a second or third click stays in the open text even when it is outside its box. On the empty canvas a double click with the Text tool then opens one block, not two in a row.
- 2026-12-26 — A closed text shows typeset and an open one shows its source, so the second click selects the word of the source under the pointer. It can differ from the word seen before opening, as the caret does today.
- 2026-12-26 — Tests written before the types, so they do not compile yet and were not run. `src/shell/clicks.rs` has only its tests; `mod.rs` declares it. The [app] test moves `InputState::started` back to let time pass.
- 2026-12-26 — *Files owned* widened by `tests/fuzz.rs` and `tests/fuzz.proptest-regressions`: `sheet_sessions_never_panic_and_change_nothing` failed on a session that ends with the button held inside an open text, where one `Cancel` ends the drag only (ADR-T278-1) and the text stays open. This predates the task. Its setup now uses `close_open_text`, as the palette test does; the assertions are unchanged and the failing seed is kept.
- 2026-12-26 — Quality. The hold and the click row moved from `gather_input` into `observe_pointer`, and `ClickRow::observe` names every event it ignores. The test helper `assert_drags` got an `expect(clippy::type_complexity)`; what it checks is unchanged.
- 2026-12-26 — Docs: `Text blocks`, the cheat sheet and the site page. No tutorial. `scripts/check.sh` and `scripts/android.sh check` pass. Manual checks left: a double and triple click on the desktop, and a double tap with the pen and a finger on the tablet.
