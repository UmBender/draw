---
id: T241
title: Result messages
status: review
wave: 111
branch: task/T241-result-messages
depends_on: [T240]
adrs: []
feature: "[[Touch interface]]"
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

- `TouchOverlay::set_notice` records a gesture notice, but nothing draws it (problem `G5`): the messages replace it, there are not two systems.
- `DrawingStore::failure()` holds the reason of the last failed save, and `Platform::wake_within` wakes the sleeping loop once ([[ADR-T240-1 The open drawing is always in a file]]). Windows has no timed wake: there a message goes at the next event.
- Rules that hold: no new crate ([[ADR-0014 Minimal dependencies and no unsafe]]), `unsafe` only in `draw-sys`, the redraw budgets ([[ADR-T24-5 Redraw budgets]]), and Linux and Windows keep behaving as they do.

## Spec

`m` is `shell::message::tests`, `ui` is `shell::tablet_ui::tests`, `app` is `shell::app::tests`, `ds` is `shell::drawing_store::tests`.

- **AC-1** — **One message.** A message has a text, a kind (done or failed) and at most one action. A new one replaces the old one, with its own full time.
  *Test:* `shell::message::tests::new_message_replaces_the_old_one`
- **AC-2** — **Timing.** It goes away after 4 seconds, 8 when it has an action; a failure stays until it is tapped or replaced. The loop wakes once to hide it, with no animation.
  *Test:* `shell::message::tests::message_expires_once`
- **AC-3** — **Place.** It sits above the bottom safe inset, the keyboard and the TeX bar, and never over the dock, in landscape, portrait and split screen. The button is at least 48 dp.
  *Test:* `shell::tablet_ui::tests::message_layout_clears_the_dock_and_insets`
- **AC-4** — **Touch.** A tap on the button runs its action once; taps elsewhere on the message do not draw on the canvas.
  *Test:* `shell::tablet_ui::tests::message_action_routes_once`
- **AC-5** — **Uses.** These speak: a save that failed, clearing a page (with *Undo*), and the outcome of PNG and SVG exports. The desktop interface shows nothing new.
  *Test:* `shell::app::tests::clear_page_offers_undo`

### More tests per criterion

| AC | Test | What it pins |
|----|------|--------------|
| 2 | `m::failure_stays_until_tapped` | no wake for a failure, still shown after an hour, closed by a tap on its body |
| 2 | `m::undo_goes_when_the_drawing_moves_on` | an *Undo* message goes when the revision or the page is not the one it was made for; other messages stay |
| 2 | `app::loop_wakes_for_the_earlier_of_save_and_message` | `earliest_wake` |
| 2 | `m::tap_on_the_text_leaves_a_done_message` | a near miss does not lose *Undo* |
| 3 | `ui::message_is_centred_or_beside_or_above_the_dock` | the middle of the screen, or above a dock with no free side |
| 4 | `m::actions_name_their_button_and_command` | the label and command of every action |
| 3 | `ui::message_text_wraps_without_losing_words` | every line fits, the lines hold the whole text, also for one word longer than a line |
| 4 | `app::message_taps_never_reach_the_canvas` | mouse, finger and pen, on the button and on the body |
| 5 | `m::texts_follow_the_outcome` | the exact texts below |
| 5 | `m::save_watch_speaks_once_per_failed_write` | `SaveWatch` |
| 5 | `ds::failed_writes_are_counted` | `DrawingStore::failed_writes` |
| 5 | `app::clear_by_keyboard_offers_undo` | `Ctrl+Backspace` with the tablet interface |
| 5 | `app::gesture_undo_speaks_only_when_it_changed_something` | *Undone* and *Redone* (`G5`) |
| 5 | `app::desktop_shows_no_message` | `TabletShell::say` does nothing when the tablet interface is off |
| 5 | `app::exports_and_saves_say_how_they_went` | the wiring, read from the source |

### Types and signatures

`src/shell/message.rs` (new, no GPU and no platform in it):

```rust
pub const SHOWN: Duration = Duration::from_secs(4);
pub const SHOWN_WITH_ACTION: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind { Done, Failed }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageAction {
    /// Undo the change that made document revision `revision` on `page`.
    Undo { revision: u64, page: usize },
    SaveAgain,
    ExportPngAgain,
    ExportSvgAgain,
}
impl MessageAction {
    pub const fn label(self) -> &'static str;  // "Undo", else "Try again"
    pub const fn command(self) -> Command;     // Undo, SaveFile, ExportView, ExportSvg
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message { pub text: String, pub kind: MessageKind, pub action: Option<MessageAction> }
impl Message {
    pub fn done(text: impl Into<String>) -> Self;      // no action
    pub fn failed(text: impl Into<String>) -> Self;    // no action
    pub fn with_action(self, action: MessageAction) -> Self;
    pub fn lifetime(&self) -> Option<Duration>;        // None for Failed
    pub fn page_cleared(page: usize, locked_left: bool, revision: u64) -> Self; // page from 0
    pub fn png_exported(result: &Result<PathBuf, ExportError>) -> Self;
    pub fn svg_exported(result: &Result<PathBuf, ExportError>) -> Self;
    pub fn save_failed(reason: &str) -> Self;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageTap { Action, Body }

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MessageBoard { /* the message, its end, whether the view is out of date */ }
impl MessageBoard {
    pub fn show(&mut self, message: Message, now: Instant);
    pub fn message(&self) -> Option<&Message>;
    /// Hides a message whose time is over. True once after every change of
    /// what is shown (`show`, `tap`, `drop_stale`, the end): redraw.
    pub fn tick(&mut self, now: Instant) -> bool;
    /// Time left until `tick` hides the message; None when nothing waits.
    pub fn wake_in(&self, now: Instant) -> Option<Duration>;
    /// Action: closes the message and answers its action. Body: closes a
    /// failure, leaves a done message, answers None.
    pub fn tap(&mut self, tap: MessageTap) -> Option<MessageAction>;
    /// Closes an Undo message made for another revision or page.
    pub fn drop_stale(&mut self, revision: u64, page: usize);
}

/// Turns what the store reports into messages, once each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SaveWatch { /* count seen, failing */ }
impl SaveWatch {
    /// `failed_writes` went up and there is a `failure`: `save_failed(failure)`. Else, failing before
    /// and `failure` is None now: `done("Saved")`. Else None.
    pub fn turn(&mut self, failed_writes: u32, failure: Option<&str>) -> Option<Message>;
}
```

Texts (page numbers from 1; `X` is the file's folder name, `F` the file name):

| Case | Text | Action |
|------|------|--------|
| page cleared | `Page 2 cleared` | *Undo* |
| page cleared, locked shapes left | `Page 2 cleared. What is locked stayed` | *Undo* |
| PNG or SVG written | `Saved to X: F` (`Saved: F` when the path has no folder name) | — |
| PNG failed | `Could not export the PNG` | *Try again* |
| SVG failed | `Could not export the SVG` | *Try again* |
| save failed | `Could not save` | *Try again* |
| save works again | `Saved` | — |
| finger gesture | `Undone`, `Redone` | — |

A failure whose reason contains `(os error 28)` (for exports: the `Display` of
`ExportError`) ends in `: the storage is full`. Other reasons are only in the log.

`src/shell/drawing_store.rs`: `pub fn failed_writes(&self) -> u32`, how many
writes failed since the start (saturating); `finish` counts.

`src/shell/tablet_ui.rs`:

```rust
#[derive(Debug, Clone, PartialEq)]
pub struct MessageLayout {
    pub frame: Aabb,
    pub text: Aabb,           // inside frame, left of the button
    pub lines: Vec<String>,   // drawn top to bottom in `text`
    pub button: Option<Aabb>, // Some exactly when the message has an action
}
pub fn layout_message(viewport: Vec2, insets: SafeInsets, state: &TabletUiState,
    editor: &Editor, message: &Message) -> MessageLayout;
pub fn message_tap(layout: &MessageLayout, pos: Vec2) -> Option<MessageTap>; // None outside
pub fn draw_message<G: Gpu>(ctx: &mut RenderCtx<G>, layout: &MessageLayout, message: &Message);
```

- The lower limit is the smallest of `safe.max.y`, `viewport.y - ime_bottom_dp` and the top of the TeX bar's frame; the message ends `FLOAT_GAP_DP` above it.
- It is centred between the safe edges. When that would touch `layout_dock(..).frame`, it is centred in the wider free side of the dock instead; when that side is under 240 dp, it goes above the dock.
- At most 480 dp wide, and `FLOAT_GAP_DP` from the safe edges and the dock.
- Text is `LABEL_TEXT_PX`, measured with `ui_text::measure`, wrapped on spaces; a word longer than a line is broken. At least 56 dp high, higher with more lines. The button is `MIN_TARGET_DP` high and at least as wide.
- Colours of the prototype: done is the light ink with text `#181616` and button text `#1c4a63`; failed has the background `#f0b9b3`.

`src/shell/app.rs`:

- `TabletShell` gets `pub messages: MessageBoard` and `pub fn say(&mut self, message: Message, now: Instant)`, which does nothing when `enabled` is false. `InputState` gets `save_watch: SaveWatch`.
- `fn earliest_wake(a: Option<Duration>, b: Option<Duration>) -> Option<Duration>`: the smaller, or the one there is. `tick_store` hands the platform the earliest of the store's wake and `messages.wake_in`, with one call of `wake_within` per turn.
- Order of a turn: `serve_effects` (SVG outcomes speak), store tick, `SaveWatch::turn`, `drop_stale`, `messages.tick` into `gathered.dirty`, `wake_within`, `present_turn`. The PNG outcome is known only after the frame is drawn: `serve_view` calls `say` and `platform.schedule_update()`, and the next turn draws it.
- `dispatch_with_shell`, tablet interface on and no palette open: `drop_stale` first; then a left press for which `message_tap` answers is consumed before `tablet_ui::route`. An action runs `apply_editor(editor, action.command(), effects)`. Both answers return true.
- `try_route_finger_to_tablet_ui`: a finger that lands on the message counts as `on_ui`.
- A clear speaks when it removed something (the document revision changed), from every way in: the palette, its quick action, a `TabletRoute::Apply`, and a key that `keymap::resolve` makes `ClearAll` with no text open. `locked_left` is `editor.page_has_shapes(page)` after the clear.
- `draw_overlay` draws the message after `tablet_ui::draw` and before the touch palette.
- `TouchOverlay` loses `notice`, `set_notice` and `notice()`, and `InputState` loses `pending_notices`. `apply_touch_action` remembers whether the last `TouchAction::Command` changed something, and `TouchAction::Notice` says *Undone* or *Redone* only then. `dispatch_touch_actions` ignores notices.

## Out of scope

- Desktop messages.
- *Share*: there is nothing to share with before [[T242 Files out of the app on Android]], which adds the action.
- The outcome of clipboard copies.

## Files owned

- `src/shell/message.rs` (new)
- `src/shell/mod.rs` (module line)
- `src/shell/tablet_ui.rs`
- `src/shell/app.rs` (wiring)
- `src/shell/touch.rs` (notices)
- `src/shell/drawing_store.rs` (`failed_writes` only; added by the spec step)
- `docs/features/Touch interface.md`

## Subtasks (one commit each)

- [x] spec — `docs(T241): …`
- [x] tests — `test(T241): …`
- [x] models — `feat(T241): …`
- [x] behaviour — `feat(T241): …`
- [x] quality — `chore(T241): …`
- [x] docs — `docs(T241): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-23 — Spec written. `src/shell/drawing_store.rs` added to *Files owned*: `failure()` alone cannot tell a second failed write with the same reason from the first.
- 2026-12-23 — UNATTENDED CHOICE: a tap on the text of a done message does nothing, so a near miss does not lose *Undo*; on a failure it closes it.
- 2026-12-23 — UNATTENDED CHOICE: *Undo* goes away as soon as the drawing or the page changes, because it would then undo something else.
- 2026-12-23 — UNATTENDED CHOICE: every failed write speaks again, also after the message was closed; the first save that works after a failure replaces it with *Saved*.
- 2026-12-23 — UNATTENDED CHOICE: the gesture notices become the messages *Undone* and *Redone*, shown only when something changed.
- 2026-12-23 — UNATTENDED CHOICE: *Share* waits for T242, so there is no button that does nothing.
- 2026-12-23 — UNATTENDED CHOICE: clippy rejects a `Duration` subtraction in the committed tests of `message.rs`; the lint is expected on the test module, and no test body changed.
- 2026-12-23 — Docs written, `scripts/check.sh` green, status `review`. To check on the tablet: the message's place in landscape, portrait and split screen, with the keyboard and TeX bar open, and its button.
