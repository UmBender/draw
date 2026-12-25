---
id: T261
title: System clipboard on Android
status: review
wave: 131
branch: task/T261-system-clipboard-on-android
depends_on: [T259]
adrs: [ADR-T261-1]
feature: "[[Touch interface]]"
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
- Today `AndroidPlatform` keeps `clipboard_text` and `clipboard_png` in memory; no other app sees them.
- `Command::Paste` pastes the shapes of the editor. The system clipboard is read only by `Ctrl+V` in an open text, `Ctrl+Shift+V` (grid) and *Paste* of the TeX bar.

## Spec

The way it works is in [[ADR-T261-1 The clipboard is described first and read on paste]].

### Criteria

- **AC-1** — **Text.** *Copy* puts text in the clipboard of Android and *Paste* reads it.
  - `android::clipboard::tests::text_goes_both_ways` — the platform on the host: text set is described as an own `Text` clip with a new stamp, and read back whole (line breaks, accents, emoji).
  - `android::clipboard::tests::description_line_is_parsed_or_refused` — every kind, both values of `own`, and bad lines give `None`.
  - `core::editor::tests::copied_text_joins_text_shapes_in_z_order` — line breaks between them; `None` with no text shape.
  - `core::editor::tests::copy_and_cut_report_copied_only_when_something_was_taken` — `Effect::Copied`.
  - `core::editor::tests::inserted_text_is_centred_selected_and_one_undo_step` — also: blank text, an open text edit and a centre that is not finite change nothing.
  - `shell::app::tests::copied_shapes_put_their_text_on_the_clipboard` — a copy with no text leaves the clip alone; with `clip_info` `None` nothing is written.
  - `shell::app::tests::paste_puts_text_from_another_app_on_the_page` — a text shape in the middle of the free view; in an open text it goes in at the cursor.
  - `tests/android.rs`: `android_clipboard_labels_its_clips_and_uses_only_stock_sdk`.
- **AC-2** — **Read only on paste.** The clipboard is read only when *Paste* is tapped.
  - `shell::app::tests::clipboard_is_read_only_on_paste` — a platform that counts reads: starting, copying, opening Insert and the `⋯`, and drawing frames read nothing; *Paste* in Insert, in the `⋯`, in the TeX bar and by `Ctrl+V` read once each.
  - `shell::insert_menu::tests::paste_takes_the_newest_copy` — the table of `paste_kind` below, row by row.
  - `shell::insert_menu::tests::paste_row_names_the_kind_of_the_clip` — note and enabled state.
  - `shell::app::tests::paste_with_nothing_usable_says_why` — the messages below, with no read of the content.
  - `tests/android.rs`: `android_clipboard_content_is_read_only_by_the_paste_methods` — `getPrimaryClip()` is only in `text` and in the image request; `info` uses `getPrimaryClipDescription()`.
- **AC-3** — **Images.** *Copy image* uses the provider of [[T242 Files out of the app on Android]]; a pasted image is placed as in [[T259 Insert menu]].
  - `shell::insert_menu::tests::pasted_image_is_placed_like_an_inserted_one` — same box, lock, tool and message as `ImageSource::File`, on an empty page and on a used one.
  - `shell::export_menu::tests::copy_image_is_offered_for_png_only`.
  - `shell::app::tests::copy_image_of_the_selection_asks_for_a_png_of_it` — from the `⋯`; the result says *Image copied*.
  - `android::storage::tests::clipboard_takes_only_a_png`.
  - `tests/android.rs`: `android_copy_image_hands_out_a_provider_address` and `android_pasted_image_goes_through_the_image_bridge`.

### Which copy is pasted

`paste_kind` looks at the first row that fits. *Remembered* is the stamp kept at
the last copy of shapes.

| `clip_info` | Shapes copied in draw | Result |
|---|---|---|
| `None` (Linux, Windows) | yes / no | `Shapes` / `Nothing` |
| empty clip | yes / no | `Shapes` / `Nothing` |
| own, or its stamp is the remembered one | yes | `Shapes` |
| kind `Text`, `Image`, `Other` | any | `Text`, `Image`, `Other` |

With a text open, *Paste* wants text: kind `Text` goes in at the cursor, any
other kind only gives a message. With `clip_info` `None` it reads as today.

### Types and signatures

`crates/draw-sys/src/android/clipboard.rs` (new, built on the host too):

```rust
pub enum ClipKind { Empty, Text, Image, Other }
pub struct ClipInfo { pub kind: ClipKind, pub own: bool, pub stamp: i64 }
impl ClipInfo {
    /// Reads `kind own stamp`, for example `text 1 1766650000000`.
    pub fn parse(line: &str) -> Option<Self>;
}
```

- `kind` is `empty`, `text`, `image` or `other`; `own` is `0` or `1`; the stamp of an empty clip is 0.
- `Platform::clip_info(&mut self) -> Option<ClipInfo>`, `None` by default. On Android, a refused or failed call gives an empty clip, never `None`.
- `ImageSource::Clipboard = 3` and `FileTarget::Clipboard = 3`; like the gallery, the second takes only a PNG.
- `AndroidPlatform` on the host keeps the text and a stamp that grows by one, so the tests above run there. On Android it calls Java. `clipboard_png` in memory goes away; `set_clipboard_png` does nothing there, because *Copy image* is a file request.
- `jni.rs`: `JavaActivity::{clip_info, clip_text, set_clip_text}` with one new slot, `CallObjectMethodA` = 36, checked by `jni_slots_match_the_jni_specification`.

`ClipboardBridge.java` (new), called through `DrawActivity`:

- `String info()`: only `getPrimaryClipDescription()`. An `image/*` type wins over text; text is `text/plain` or `text/html`; `own` compares the label with `draw`; the stamp is `getTimestamp()`.
- `String text()`: `getPrimaryClip()`, then `getText()` of the first item. Never `coerceToText`, which would open an address.
- `void setText(String text)`: a plain text clip with the label `draw`.
- `ImageBridge`, source 3: takes the address of the first item of the clip and goes on in `convert`. With no address it reports `FAILED` and a reason.
- `FileBridge`, target 3: prepares the file like `share`, then sets a clip with the address of `ShareProvider` and the label `draw image`. The system gives the reader permission for the address of a clip; the provider must keep `grantUriPermissions`.

`draw-core`:

```rust
Effect::Copied
impl Editor {
    pub fn copied_text(&self) -> Option<String>;
    /// `center` is in world coordinates.
    pub fn insert_text(&mut self, text: &str, center: Vec2) -> Option<ShapeId>;
}
```

`insert_text` uses the current colour and the size of a new text on the screen
(as `grid_from_clipboard`), takes the Select tool and selects only the new shape.
Control characters are treated as in a paste into an open text.

`src/shell/insert_menu.rs`:

```rust
pub enum PasteKind { Shapes, Text, Image, Other, Nothing }
pub fn paste_kind(clip: Option<ClipInfo>, copied: bool, remembered: Option<i64>) -> PasteKind;
impl InsertItem {
    pub const fn note(self, paste: PasteKind) -> &'static str;
    pub const fn is_enabled(self, paste: PasteKind) -> bool;
}
```

### Interface

- Insert, row *Paste*: *Copied shapes*, *Text*, *Image*, *Nothing copied*; for `Other`, *Cannot be pasted here*. The last two are disabled.
- `⋯` of the selection bar: *Paste* follows the same rule and is always enabled, and there is a new *Copy image* (`SelectionControlKind::CopyImage`). It exports the selection as a PNG with the options of the export panel.
- Export panel: *Copy image* (`ExportDestination::Clipboard`), PNG only, 48 dp high.
- Messages: *Image copied*; *Nothing to paste*; *draw cannot paste this*; *There is no text to paste*; *Could not paste the image: …*; *Could not copy the image: …*.

### Wiring in `app.rs`

- *Paste* of Insert and of the `⋯`, and `Ctrl+V` outside a text when no panel takes the keys, set `shell.paste_asked`. `sync_ime` handles only the open text today; one step after the input now handles both cases. It asks for `clip_info` first, and reads only what `paste_kind` says.
- With `clip_info` `None`, `Ctrl+V` stays the `Command::Paste` of the editor.
- `Effect::Copied` is handled before the paste of the same frame.
- The shell keeps the last `ClipInfo` for the row. It is asked for once, when Insert opens, not in every frame.

## Out of scope

- Anything the criteria do not name.
- The words of the clip in the menu, *Paste here* ([[T263 Canvas menu on a long press]]), and shapes passed to another copy of draw.

## Files owned

- `crates/draw-sys/src/platform.rs`
- `crates/draw-sys/src/android/`
- `packaging/android/app/src/main/java/io/github/umbender/draw/`
- `tests/android.rs`
- `src/shell/insert_menu.rs`
- `src/shell/app.rs` (wiring)
- `docs/features/Touch interface.md`

Widened by the policy of the batch plan, with the smallest edits:

- `crates/draw-core/src/core/editor.rs`, `crates/draw-core/src/machine/effect.rs`
- `src/shell/export_menu.rs`, `src/shell/tablet_ui.rs`, `src/shell/message.rs`
- `src/shell/gpu_native.rs` (passes `clip_info` on to the platform inside)

## Subtasks (one commit each)

- [x] spec — `docs(T261): …`
- [x] tests — `test(T261): …`
- [x] models — `feat(T261): …`
- [x] behaviour — `feat(T261): …`
- [x] quality — `chore(T261): …`
- [x] docs — `docs(T261): …`

## Learning path

No tutorial: the task teaches no new Rust idea.

## Log

- 2026-12-25 — Spec written on top of T260, which is in review and not merged.
- 2026-12-25 — UNATTENDED CHOICE: the clipboard is described first and read on *Paste*; the newest copy wins by the stamp of the clip (ADR-T261-1).
- 2026-12-25 — UNATTENDED CHOICE: the clip of *Copy image* has its own label. After *Copy image*, *Paste* gives that image, even when shapes were copied before.
- 2026-12-25 — UNATTENDED CHOICE: the Insert row says *Text* or *Image*. The prototype shows the words of the clip, which would need a read before *Paste*.
- 2026-12-25 — UNATTENDED CHOICE: a clip with an image and text is pasted as an image.
- 2026-12-25 — UNATTENDED CHOICE: *Paste* with a text open never adds shapes or images; without text in the clip it says so.
- 2026-12-25 — For the tests step: the tests of `insert_menu.rs` that call `note(bool)` and `is_enabled(bool)`, and the lists of controls in `tablet_ui.rs` and `export_menu.rs`, change with the new signatures and controls. Name each one here.
- 2026-12-25 — Tests written. The unit tests do not compile, because the types, methods and variants of the spec do not exist yet, so none of their assertions has run. The four new tests of `tests/android.rs` run and fail; the other 25 pass.
  - Text that Android describes and then does not give (`text()` is `None`) says *There is no text to paste*.
  - Names the tests need: `TabletShell::paste_asked` becomes `pub`; the `⋯` *Paste* gives `TabletRoute::PasteClipboard`; `SelectionControlKind::CopyImage` gives `TabletRoute::Export`; `FileBridge` and `ImageBridge` have a constant `CLIPBOARD = 3`.
- 2026-12-25 — Existing tests changed on purpose: `menu_lists_the_sources` (`PasteKind` for `bool`), `paste_needs_something_copied` (the row now asks the shell to paste; the pasted shape is checked in `app.rs`), `assert_selection_overflow_routes` (*Paste* route, *Copy image*) and the export panel test with the list of destinations in `tablet_ui.rs`.
- 2026-12-25 — Models written; every test compiles on the host. 22 tests fail and all of them wait for the behaviour. The Android build was not run in this step.
  - `todo!()` bodies: `ClipInfo::parse`, `Editor::{copied_text, insert_text}` and `paste_kind`. Until `paste_kind` has a body, opening Insert panics.
  - `TabletUiState` has two new fields, `clip` and `copied_stamp`; the app does not set them yet.
  - The `⋯` already gives `PasteClipboard` and the export request of *Copy image* (label *Image*, since the cell is 84 dp wide).
- 2026-12-25 — Left for the behaviour step:
  - the four bodies above, and `Effect::Copied` from copy and cut;
  - `AndroidPlatform`: `clip_info`, the text and its stamp on the host, no `clipboard_png`; PNG only for `FileTarget::Clipboard`;
  - `jni.rs`: `clip_info`, `clip_text`, `set_clip_text` and slot 36 (moved here from the models step, to be built together with the Java);
  - Java: `ClipboardBridge`, `DrawActivity`, source 3 of `ImageBridge`, target 3 of `FileBridge`;
  - *Copy image* in the export panel, the messages, and the wiring in `app.rs`; then `scripts/android.sh build`.
- 2026-12-25 — Behaviour done: the unit tests, `tests/android.rs` and `scripts/android.sh build` pass. Nothing was tried on a tablet.
  - `Ctrl+V` in an open text pastes at once, in the order of the keys; the other ways wait until after the input.
- 2026-12-25 — UNATTENDED CHOICE: the export panel has its destinations in two rows of two.
- 2026-12-25 — Test helper corrected: `bar_spot` in `app.rs` now also looks in the open `⋯`; without it four of the new tests could not find their button. No assertion changed.
- 2026-12-25 — Existing test changed on purpose: `export_panel_fits_every_window` counts 11 controls, not 10, because of *Copy image*. The panel has a fifth row, so the four destinations keep their full labels.
- 2026-12-25 — Quality done: `scripts/check.sh` and `scripts/android.sh check` pass. No Java changed since the last `scripts/android.sh build`.
  - Copy and cut share `Editor::take_copy`, which ends an open gesture before it looks at the selection.
  - The test helper `their_clip` in `app.rs` gives a `ClipInfo`, not an `Option`, for clippy. No assertion changed its meaning.
- 2026-12-25 — Manual checks for the owner: text and an image both ways with another app; no clipboard notice until *Paste* is tapped.
- 2026-12-25 — Docs step done; status `review`. No tutorial. For the integrator: *Limits* of [[Editing tools]] still says that there is no system clipboard, which is now true only on Linux and Windows; that note is not in *Files owned*.
