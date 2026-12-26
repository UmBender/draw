---
id: T282
title: Select text by touch
status: review
wave: 147
branch: task/T282-select-text-by-touch
depends_on: [T281]
adrs: ["[[ADR-T282-1 The shell grabs an end of the text selection]]"]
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

Tests live in the `mod tests` of the file named in brackets: [text] is `core/tools/text.rs`, [editor]
`core/editor.rs` (`mod tests::text_selection`), [touch] `src/shell/text_selection.rs`, [ui]
`tablet_ui.rs`, [back] `back.rs`, [ime] `android/ime.rs`, [app] `app.rs`.

- **AC-1** — **Handles.** In the tablet interface a selection has a handle at each end, 48 dp to touch, that a finger or the pen drags; crossing them swaps the ends.
  - [text] `selection_ends_are_the_lines_of_both_ends`, `hold_end_puts_the_caret_at_that_end`
  - [editor] `text_grab_end_drags_that_end_and_crosses_the_other`, `text_grab_end_needs_a_selection_and_no_gesture`
  - [touch] `handles_hang_under_the_ends_and_are_48_dp`, `handle_with_no_room_below_goes_over_its_line`, `nearest_handle_wins_where_two_overlap`, `handle_never_covers_its_own_line`
  - [app] `finger_and_pen_drag_the_text_handles`, `tap_on_a_text_handle_keeps_the_selection`, `other_finger_does_not_move_a_held_handle`, `triple_tap_still_selects_the_line`
- **AC-2** — **Bar.** Over the selection, or under it when there is no room: *Cut*, *Copy*, *Paste*, *Select all*. With nothing selected, a tap on the caret shows *Paste* and *Select all*. It stays inside the safe area, above the soft keyboard and off the TeX bar.
  - [touch] `text_bar_is_over_the_selection_or_under_it`, `text_bar_stays_in_the_free_area` (window sizes, dock edges, keyboard and TeX symbols open), `text_bar_hides_during_a_drag_and_under_a_popover`, `caret_bar_goes_when_the_text_or_caret_changes`
  - [app] `text_bar_cuts_copies_pastes_and_selects_all`, `text_bar_reads_the_clipboard_only_on_paste`, `tap_on_the_caret_shows_and_hides_the_short_bar`, `tap_beside_the_caret_of_an_empty_text_keeps_it_open`, `finger_places_the_caret_with_the_select_tool`
- **AC-3** — **Soft keyboard.** A letter, a suggestion or a deletion of the soft keyboard replaces the selection, and the composing text is not doubled.
  - [ime] `ime_selecting_forgets_the_composition`, `ime_delete_with_a_selection_is_one_backspace`, `ime_selecting_ends_with_the_first_text`
  - [app] `selecting_restarts_the_keyboard_once`, `keyboard_input_replaces_the_selection` (a letter, a suggestion, a deletion, through `ImeState`)
- **AC-4** — **Back.** Back closes the bar and the selection before the text, one layer at a time.
  - [back] `back_closes_the_text_bar_then_the_selection_then_the_text`, `back_closes_the_caret_bar_then_the_text`
  - [touch] `closed_bar_comes_back_with_another_selection_or_a_handle`
- **AC-5** — **Desktop.** Without the tablet interface nothing new is drawn.
  - [app] `desktop_selection_has_no_handles_and_no_bar` (the handles and the bar are only reached from `tablet_ui::{draw, route, hits_ui}`, and a press where a handle would be goes to the text)

### Types and signatures

`crates/draw-core/src/core/tools/text.rs`

```rust
/// One end of a selection, in the order of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEnd { Start, End }

// TextEdit:
/// World segments, top to bottom, where the selection starts and ends.
pub fn selection_ends(&self) -> Option<[[Vec2; 2]; 2]>;
/// The caret goes to `end` and the fixed end to the other. False without a selection.
pub fn hold_end(&mut self, end: TextEnd) -> bool;
```

`crates/draw-core/src/core/editor.rs`: `pub fn grab_text_end(&mut self, end: TextEnd) -> bool`
([[ADR-T282-1 The shell grabs an end of the text selection]]). It is false, and changes nothing,
without a selection, with a gesture in progress, or under the palette or the sheet. Otherwise it
calls `hold_end`, puts `clicks` back to 1 and starts `Gesture::select_text(Left, SelectBy::Char)`.
The moves and the release that follow are those of any drag that selects.

`src/shell/text_selection.rs` (new)

```rust
/// What the tablet interface remembers about the open text. `Copy`, `Default`, `PartialEq`.
pub struct TextTouch {
    held: Option<Vec2>,              // finger minus the middle of the held end, in dp
    closed: Option<(usize, usize)>,  // the selection whose bar was closed
    shown: Option<(usize, usize)>,   // caret and text length that show the short bar
    tapped: Option<((usize, usize), bool)>, // the same at a press on the caret; was it shown
}

pub struct TextHandle { pub end: TextEnd, pub tip: Vec2, pub touch: Aabb, pub over: bool }

/// The view inside the safe area, over the keyboard, the TeX bar and its symbols.
pub fn free_area(viewport: Vec2, insets: SafeInsets, state: &TabletUiState, editor: &Editor) -> Aabb;
pub fn handles(editor: &Editor, free: Aabb) -> Vec<TextHandle>;
pub fn hit_handle(handles: &[TextHandle], pos: Vec2) -> Option<TextHandle>;
pub fn layout_text_bar(viewport: Vec2, insets: SafeInsets, dock: &DockLayout,
    state: &TabletUiState, editor: &Editor) -> Option<SelectionBarLayout>;
/// Before the other surfaces: the moves and the release of a held handle.
pub fn route_held(touch: &mut TextTouch, editor: &Editor, event: &InputEvent) -> Option<TabletRoute>;
/// After them: a press on a handle, or a tap on the caret.
pub fn route_text(state: &mut TabletUiState, editor: &Editor, free: Aabb, event: InputEvent) -> TabletRoute;
pub fn draw_handles<G: Gpu>(ctx: &mut RenderCtx<G>, editor: &Editor, free: Aabb);
// TextTouch: `is_holding(&self) -> bool`, `close_bar(&mut self, editor: &Editor)`.
```

- **Handles.** `tip` is the bottom of the line at that end. `touch` is 48 dp wide, centred on the
  drop, and hangs 48 dp down from the line, so it never covers its own line and a third tap still
  selects the line. The drop is 18 dp, left of the tip at the start and right of it at the end. When
  `touch` passes the bottom of `free`, `tip` is the top of the line and the handle stands over it
  (`over`). Where two overlap, the nearest centre wins. `hit_handle` is not asked during a gesture.
- **Held.** The press gives `TabletRoute::GrabText(TextEnd)`, which calls `grab_text_end`. Moves and
  the release go on minus `held`, so a tap changes nothing. Other presses are swallowed. `held` ends
  when the gesture is gone. Samples of another finger are dropped while a finger holds a handle, but
  its `Up` and `Cancel` still reach the touch router. While dragging, a selection that is empty for a
  moment draws one handle at the caret; released there, nothing is selected.
- **Bar.** A `SelectionBarLayout` without sub-menu, drawn by `draw_selection_bar_overlay`. The place
  comes from the code of `layout_selection_bar`, taken out as
  `place_bar(target, above, below, size, free, dock) -> Aabb` with no change for shapes. The gap is
  16 dp, or 56 dp on a side with handles. `None` during a gesture, with a popover, the palette or the
  sheet open, or when closed. It is asked before the handles, and after the TeX bar and the dock.
- **Commands.** *Cut*, *Copy* and *Select all* forward `Ctrl+X`, `Ctrl+C` and `Ctrl+A`; *Paste* is
  `TabletRoute::PasteClipboard`. *Copy* keeps the selection and closes the bar. *Paste* and
  *Select all* close the short bar.
- **Tap on the caret.** A press in the box of the text, or within 24 dp of the caret, with nothing
  selected. One outside the box is moved to the middle of the caret, so a finger does not close an
  empty text by missing its box. If the caret and the text are the same after the release and
  nothing is selected, the short bar shows, or hides if it was shown. The press that opens a text
  does not count. Keys, characters and pastes hide it, and so does a caret or a length that differs.

`src/shell/tablet_ui.rs`: `TabletUiState::text: TextTouch`, `TabletRoute::GrabText(TextEnd)`; `route`,
`hits_ui` and `draw` use the functions above. The handles are drawn under the dock and the bars.

`src/shell/back.rs`: `BackLayer::TextBar` and `BackLayer::TextSelection`, over `Text`. The first calls
`close_bar`. The second sends `ArrowRight`, which leaves the caret at the end of the selection.

`crates/draw-sys`: `ImeState::set_selecting(&mut self, selecting: bool)` and
`Platform::set_ime_selecting(&mut self, _selecting: bool) {}`, which Android passes on.

- False to true forgets the composition. While true, `Delete` with any count above 0 is one
  `Backspace`. The first event that emits text or a deletion makes it false. An empty `Commit` or
  `Compose` still does nothing.

`src/shell/app.rs`: `sync_ime` calls `set_ime_selecting` each frame, and restarts the keyboard when a
selection appears (none to some), not on each move of a handle. `set_finger_draws` is also true while
a text is open.

## Out of scope

- The magnifier of Android.

## Files owned

- `src/shell/tablet_ui.rs`, `src/shell/back.rs`, `src/shell/app.rs`
- `src/shell/text_selection.rs` (new), `src/shell/mod.rs`
- `crates/draw-sys/src/android/ime.rs`
- `crates/draw-core/src/core/tools/text.rs`, `crates/draw-core/src/core/editor.rs`, `crates/draw-sys/src/platform.rs`, `crates/draw-sys/src/android/mod.rs` (see *Log*)

## Subtasks (one commit each)

- [x] spec
- [x] tests, part 1: [text], [editor], [touch], [back], [ime]
- [x] tests, part 2: [app] (see *Log*)
- [x] models
- [x] behaviour
- [x] quality
- [x] docs

## Log

- 2026-12-26 — Planned. The owner asked for full text editing in text blocks.
- 2026-12-26 — Spec written.
- 2026-12-26 — UNATTENDED CHOICE: the defaults of the plan are used: a finger or the pen places the caret, a drag selects, a double tap selects a word, the bar looks like the one of shapes, *Paste* reads the clipboard only when tapped.
- 2026-12-26 — UNATTENDED CHOICE: the core lets the shell grab an end of the selection (ADR-T282-1), and the platform tells the keyboard state that text is selected. Without that, a keyboard that deletes several characters at once would remove the selection and more. *Files owned* is widened by the text tool, the editor, the platform trait and its Android side.
- 2026-12-26 — UNATTENDED CHOICE: three Backs for a selected text: the bar, the selection, the text. With the bar closed, the handles stay, so a bar over long text can be put away. It returns with another selection or a touch of a handle.
- 2026-12-26 — UNATTENDED CHOICE: *Copy* keeps the selection and closes the bar, which shows that the tap worked.
- 2026-12-26 — UNATTENDED CHOICE: while a text is open a finger reaches it with every tool, not only with the Text tool. One finger outside the text then closes it instead of moving the view.
- 2026-12-26 — The tests are two commits: they did not fit one session. Part 1 is formatted and read against its helpers; `draw-core` and `draw-sys` fail to compile only for the names of the spec that do not exist yet (the shell tests were not compiled). Left for part 2, before the models: the 11 [app] tests of the spec, after `taps_apart_by_time_or_place_are_single` (`ImeRig`, `tapped_hello`, `hello_col`). `ImePlatform` needs an `ImeState` that `set_ime_selecting` reaches, and `queue_touch` a second pointer. Then run `cargo fmt`.
- 2026-12-26 — Tests, part 2: the 12 [app] tests. `ImePlatform` keeps an `ImeState`, and `ImeRig` has `queue_pointers` and `ime`. They were not compiled, because the names of the spec do not exist yet: the models step has to fix what does not compile in them, without weakening one.
- 2026-12-26 — Models: the types and signatures of the spec, with `todo!()` bodies. Two tests did not compile, because there is no command that opens the palette or the sheet: `text_grab_end_needs_a_selection_and_no_gesture` calls the editor's own `open_palette` and `open_sheet`, and `text_bar_hides_during_a_drag_and_under_a_popover` opens them by their keys. Their checks are the same. Left for the behaviour: `place_bar`, `BackLayer::{TextBar, TextSelection}` in `topmost`, the calls in `tablet_ui::{route, hits_ui, draw}` and `app::sync_ime`, and the bodies.
- 2026-12-26 — Behaviour: every body and call is written (core, `ime`, `text_selection`, `tablet_ui`, `back`, `app`). A finger that rolls beside the caret is kept on it until something is selected. A press clears a closed bar, so the same word selected again shows it. Text copied by a touch is written to the clipboard after the touches of the frame; only the keys were written before. All tests pass. Left for the quality: clippy (Linux and Windows), docs, `scripts/android.sh check`.
- 2026-12-26 — Quality: the matches on input events name every variant, and `app::sync_viewport` was taken out of `gather_input`, which was too long. In the tests only the form of some checks changed (`assert_eq!` with an empty list, method paths). `scripts/check.sh` and `scripts/android.sh check` pass. No Java changed. Left for the docs: `Text blocks.md`, `Touch interface.md`, the keys if any changed, and the status.
- 2026-12-26 — UNATTENDED CHOICE: a handle hangs under its line, and stands over it when the TeX bar or the keyboard leaves no room below.
- 2026-12-26 — Docs: `Text blocks` and `Touch interface`. No key changed, so the cheat sheet and the site page stay as they are. No tutorial. `scripts/check.sh` passes; `scripts/android.sh check` passed in the quality step and only docs changed since. Manual checks left, on the tablet: drag both handles with a finger and with the pen, the place of the bar with the keyboard open, a suggestion and a held deletion of the soft keyboard over a selection, and the three Backs.
