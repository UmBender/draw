---
title: Tablet flows proposal
task: "[[T237 Tablet flow survey]]"
date: 2026-12-22
status: decided
tags: [proposal]
---

# Tablet flows proposal

Which activities still follow a desktop flow on the tablet, and which menus
should replace them?

[[Tablet interaction proposal]] gave every command a touch path. That is not the
same as an activity that works from start to end. On the desktop, draw relies on
things around it: a terminal that opens files and prints messages, a file
manager that shows the exported PNG, a keyboard with modifiers. The tablet has
none of them, so the button is there but the activity stops half way.

**Main finding:** on Android, *Save*, *PNG* and *SVG* write nothing and say
nothing, and there is no autosave. An exported PNG goes nowhere. This is a defect
to fix whatever the verdicts on the menus are ([D1](#d1-storage-and-autosave-that-work-on-android)).

**Prototype:** [tablet-flows-prototype.html](tablet-flows-prototype.html)
([[T238 Tablet flow prototype]]) — open it in a browser and try each flow.

**Where it stands (2026-12-22):** the owner accepted the sixteen ideas of the
first round and all the recommendations, and asked for more on images and PDF:
the tablet is mainly for **solving exercise lists and writing on images**. That
is the [second round](#images-and-pdf), accepted the same day. All ideas are
accepted except L3, which is `later`. [[T239 Plan the tablet flow tasks]] turned
them into the [tasks](#tasks).

## Limits every idea is measured against

| Limit | Value | Source |
|-------|-------|--------|
| Target device | Lenovo Tab M11 (TB330FU), Android 15, pen and fingers | [[T226 Tablet interaction proposal]] |
| Desktop | Linux and Windows interface and behaviour do not change | [[ADR-T231-1 Adaptive tablet touch interface and overlay routing]] |
| Dependencies | No AndroidX, no Kotlin, no new crate without an ADR | [[ADR-0014 Minimal dependencies and no unsafe]], [[ADR-T229-1 Android Platform backend and lifecycle]] |
| File format | `.draw` files stay the same on every system | [[ADR-T108-1 The draw file format and its promise]] |
| Touch targets | At least 48 dp, 8 dp apart | [[ADR-T231-1 Adaptive tablet touch interface and overlay routing]] |
| Redraw | Overlay under 2 ms, full under 16 ms, idle CPU about 0 % | [[ADR-T24-5 Redraw budgets]] |
| Dock space | The landscape dock is full: 22 targets, 1236 of 1280 dp | measured in the running interface |

The last one matters most here: **nothing can be added to the dock without taking
something out.**

## How this was checked

- **Code** — read on `main` at `4710437`. File names are given per finding.
- **Seen** — the tablet interface was run on Linux with `--tablet-ui` in a
  1280 × 800 window and its menus captured.
- **Tablet** — not confirmed on the device yet: the tablet was unplugged during
  the survey. The findings that need it are marked, and listed under
  [To confirm on the tablet](#to-confirm-on-the-tablet).
- **Android** — platform facts come from Android's documentation, linked under
  [Sources](#sources).

## Findings

Severity: **broken** — the activity cannot be finished; **misleading** — it
works, but not as the interface suggests; **awkward** — it works, with more steps
or guessing than it should.

### Drawings and files

| Id | Today | Severity | Evidence |
|----|-------|----------|----------|
| A1 | *Save* does nothing. `files_dir()` is `None` on Android, so `save_file` logs an error and returns | broken | Code: `src/shell/paths.rs`, `src/shell/app.rs` (`save_file`) |
| A2 | There is no autosave. `state_dir()` is `None` too, so the autosaver has no folder; the flush when the app is paused has nowhere to write | broken | Code: `src/shell/paths.rs`, `src/shell/autosave.rs` |
| A3 | If Android ends the app in the background, the drawing is lost: nothing is saved and nothing is restored at start | broken | Code: `run_android` starts with default options; follows from A2 |
| A4 | There is no way to open a drawing or start a new one. On the desktop that is a command-line argument | broken | Code: `src/shell/options.rs` is the only way in |
| A5 | A drawing has no name on screen. Files are named by date and time, which only works with a file manager at hand | awkward | Code: `src/shell/file.rs` (`default_path`) |
| A6 | Opening a `.draw` file from Files, or sharing an image to draw, is not possible: the app only declares the launcher entry | broken | Code: `AndroidManifest.xml` |

### Exporting

| Id | Today | Severity | Evidence |
|----|-------|----------|----------|
| B1 | *PNG* and *SVG* write nothing, for the same reason as A1 | broken | Code: `src/shell/app.rs` (`serve_view`, `export_svg`) |
| B2 | Nobody says where the file went or that it failed. The message goes to stderr and to a log that has no folder on Android either | broken | Code: `src/shell/app.rs`, `src/shell/diag/mod.rs` |
| B3 | *PNG* exports what is on screen and *SVG* the whole page. The labels do not say so; after a pinch zoom the PNG is an accidental crop | misleading | [[PNG export#Limits]]; seen: labels are "PNG" and "SVG" |
| B4 | There is no *Share*, which is how files leave an app on Android. The pieces for the system file picker exist but nothing calls them | broken | Code: `crates/draw-sys/src/android/storage.rs` (`SafQueue` has no caller) |
| B5 | The background and the dots of the grid cannot be left out of the image | awkward | [[PNG export#Limits]] |

### Bringing things in

| Id | Today | Severity | Evidence |
|----|-------|----------|----------|
| C1 | A background image cannot be added. The Pages panel says "Background: none" and offers no way to choose one: it needs `--background` | broken | Code: `src/shell/options.rs`; seen: Pages panel |
| C2 | The clipboard is private to draw: text and images do not pass between draw and other apps | broken | Code: `crates/draw-sys/src/android/mod.rs` (`clipboard_text`) |
| C3 | *Copy the selection as an image* is in the command list and does nothing useful, because of C2 | misleading | Code: `set_clipboard_png` on Android only stores the bytes |
| C4 | *Paste* sits in the `⋯` of the selection bar, which only exists while something is selected. To paste on an empty page, you must find it in the command list | awkward | Code: `src/shell/tablet_ui.rs` (`layout_selection_sub_popover`) |

### Finding tools

| Id | Today | Severity | Evidence |
|----|-------|----------|----------|
| E1 | `⋯` is four menus in one: document actions, *Clear*, layout settings and a list of 72 commands | awkward | Seen; code: `src/shell/command_palette.rs`, `keymap.rs` |
| E2 | Labels need guessing: "Finger", "Top", "R-Hand", "Unlock", "Sm:low", "Num", "C-", "R+" | misleading | Seen |
| E3 | *Clear* is one tap, in the same row as *Save* and *PNG*, and nothing tells you that it can be undone | awkward | Seen |
| E4 | "Filter commands…" looks like a search field but does not open the keyboard, which only opens for text blocks | misleading | Code: `src/shell/app.rs` (`ImeSync`) |
| E5 | The command list shows keyboard shortcuts ("D", "W") on a device without a keyboard, and lists *Redo* and *Delete selection* twice | awkward | Seen; code: `keymap.rs` |
| E6 | *Bucket fill* is not in the landscape dock. It is in the Shapes panel, which landscape does not have, so it is only in the command list | awkward | Code: `src/shell/tablet_ui.rs` (`expanded_dock_kinds`) |
| E7 | Pen width, anti-tremor, snapping and node numbering share one panel for every tool | awkward | Seen: Style panel |
| E8 | A perfect square or circle needs `Shift`. Holding the pen still at the end of a stroke covers freehand shapes, not the shape tools | awkward | [[Tablet interaction proposal]], part B of the inventory |
| E9 | The gestures (two-finger tap to undo, hold to straighten) are not explained anywhere in the app | awkward | Code: the only help is the shortcut sheet, opened with `?` |

### Pages, settings and leaving

| Id | Today | Severity | Evidence |
|----|-------|----------|----------|
| G1 | Page tiles show a number and no picture, so finding a page means opening each one | awkward | Seen: Pages panel |
| G2 | Clearing works only on the current page, and is not in the Pages panel | awkward | Seen |
| G3 | Every setting is forgotten when the app closes: finger drawing, dock position, handedness | misleading | Code: `TabletShell::new` starts from defaults |
| G4 | Back does not close an open menu. The key is taken by the app and mapped to nothing | misleading | Code: `android/ffi.rs`, `android/keymap.rs`; **confirm on the tablet** |
| G5 | Undo and redo by finger tap give no sign. A notice is recorded but never drawn | awkward | Code: `src/shell/app.rs` (`TouchOverlay::notice` is not read by `draw_touch_overlay`) |

### Activities that already fit

Drawing, erasing, pan and zoom, undo and redo, the selection bar's main actions,
and typing text and TeX with the bar above the keyboard. They need no new menu.

### To confirm on the tablet

- A1–A3 and B1: tap *Save* and *PNG*, look for files, then end the app and reopen it.
- G4: the Back gesture with a panel open, and on the canvas.
- Volume buttons while draw is open: the app marks every key as handled, so they
  may stop working. If so, it is a bug for its own fix.

## How others solve the same activities

| Activity | Pattern | Seen in |
|----------|---------|---------|
| Saving | No save button; notes are saved as you go | [Samsung Notes](https://www.samsung.com/us/support/answer/ANS10001384/) |
| Exporting | *Export this page*, then format and options | [GoodNotes](https://support.goodnotes.com/hc/en-us/articles/7353742824975) |
| Saving versus sharing | Two separate actions: *Save as file* (you pick the folder) and *Share* (you pick the app) | [Samsung Notes](https://www.samsung.com/us/support/answer/ANS10002404/) |
| Image options | Resolution and background are choices of the export | [Concepts](https://concepts.app/android/manual/export) |
| Bringing in | One import button: photos, files, clipboard | [Concepts](https://concepts.app/android/manual/import) |

These lines come from search summaries of the linked pages, not from using the
apps.

## The proposed structure

Each menu answers one question, so it is clear where to look:

| Question | Menu | Opens from |
|----------|------|------------|
| Which drawing? | **Drawings** screen | Back, or *All drawings* in the drawing menu |
| What about this drawing? | **Drawing menu**: name, new, duplicate, settings, help | the drawing's name, at the start of the dock |
| How do I get it out? | **Export** | its own dock button |
| How do I bring something in? | **Insert**: photo, camera, file, PDF, paste | the `+` in the dock |
| Which exercise list? | **Open PDF**, then the **page chooser** | the Drawings screen, Insert, or *Share* in another app |
| Which page? | **Pages** | `‹ 3/12 ›` in the corner |
| How does this tool behave? | **Tool options** | a second tap on the tool in use |
| What about this spot? | **Canvas menu**: paste, select all, insert | holding a finger on the canvas |

`⋯` disappears. To make room, the five shape tools become one *Shapes* button
that shows the last shape used, and the page buttons move to the corner.
In portrait the *Redo* button also leaves the dock; the three-finger tap and the
command list still have it.

## How the ideas are scored

- **Value** 1–5 for someone writing maths by hand on the tablet.
- **Cost** = size (S 1, M 2, L 4) + risk (low 0, medium 1, high 2).
- **Score** = value ÷ cost.

Value and risk are judgement calls; treat small differences as ties.

## Ranking

The owner fills *Verdict* with `accepted`, `later` or `rejected`. The ideas `L`
and `I` are the second round.

| # | Idea | Value | Size | Risk | Cost | Score | Verdict |
|---|------|-------|------|------|------|-------|---------|
| 1 | X3 Result messages | 5 | S | low | 1 | 5.00 | accepted |
| 2 | H1 Back closes the topmost layer | 4 | S | low | 1 | 4.00 | accepted |
| 3 | O2 A command list for touch | 3 | S | low | 1 | 3.00 | accepted |
| 4 | D1 Storage and autosave that work on Android | 5 | M | low | 2 | 2.50 | accepted |
| 5 | X1 Export menu | 5 | M | low | 2 | 2.50 | accepted |
| 6 | D3 Drawing menu on the name | 4 | M | low | 2 | 2.00 | accepted |
| 7 | N2 System clipboard | 4 | S | medium | 2 | 2.00 | accepted |
| 8 | O1 Settings that are remembered | 4 | M | low | 2 | 2.00 | accepted |
| 9 | O3 Tool options on a second tap | 4 | M | low | 2 | 2.00 | accepted |
| 10 | O4 Gesture guide | 2 | S | low | 1 | 2.00 | accepted |
| 11 | X2 Gallery, folder and share | 5 | M | medium | 3 | 1.67 | accepted |
| 12 | L1 Open a PDF and write on it | 5 | M | medium | 3 | 1.67 | accepted |
| 13 | P1 Pages panel with previews and actions | 3 | M | low | 2 | 1.50 | accepted |
| 14 | N1 Insert menu | 4 | M | medium | 3 | 1.33 | accepted |
| 15 | I2 Any photo, and the camera | 4 | M | medium | 3 | 1.33 | accepted |
| 16 | D2 Drawings screen | 5 | L | medium | 5 | 1.00 | accepted |
| 17 | D4 Open and receive files from other apps | 3 | M | medium | 3 | 1.00 | accepted |
| 18 | N3 Canvas menu on a long press | 3 | M | medium | 3 | 1.00 | accepted |
| 19 | L2 As many pages as the list has | 5 | L | medium | 5 | 1.00 | accepted |
| 20 | I1 Images you can move, resize and crop | 5 | L | medium | 5 | 1.00 | accepted |
| 21 | L3 Export the annotated PDF | 3 | L | medium | 5 | 0.60 | later |

## Recommended short list

| Build order | Idea | Why |
|-------------|------|-----|
| 1 | D1 Storage and autosave that work on Android | Work is lost today. Everything else depends on it |
| 2 | X3 Result messages | Without it, a working export still looks broken |
| 3 | X1 Export menu | Says what is exported and where it goes |
| 4 | X2 Gallery, folder and share | The destinations X1 offers; X1 is not useful on Android without it |
| 5 | H1 Back closes the topmost layer | Small, and every new menu needs it |

Then the second round, in this order: D2 and D3 (a list needs its own drawing),
L2 (a list has more than six pages), L1, I1, I2. O1, N2 and the rest follow.

## Decisions for the owner

**Decided on 2026-12-22:** decisions 1 to 11, all as recommended. The PDF goes in
but does not need to come out annotated for now (L3 is `later`; the owner may
still change this).

**Second round:**

8. **A photo on an empty page: locked or movable?** Locked, it fills the page and
   the pen writes on it at once. Movable, you place it first. Recommendation:
   **locked on an empty page, movable on a page that already has something**. One
   tap changes it either way.
9. **Where are the page buttons?** With a list you change pages all the time.
   Recommendation: **a small `‹ 3/12 ›` in the bottom corner, away from the
   writing hand**, instead of a button in the dock.
10. **Where does a PDF open?** Recommendation: **as a new drawing** with the name
    of the file; the page chooser also offers *This drawing*.
11. **White or dark paper?** draw's default ink is light grey and almost vanishes on
    a white PDF page. Dark paper shows the page with inverted lightness, so the
    six colours stay readable. Recommendation: **PDF pages open dark, photos
    keep their colours**, with a *Dark paper* switch on every image.

**First round:**

1. **What opens when draw starts?** The last drawing, or the Drawings screen?
   Recommendation: **the last drawing**, so that the pen can write at once.
2. **Is there still a Save button?** Recommendation: **no**. The drawing is
   always saved, as in the note apps, and the menu says "Saved". *Save a copy to a
   folder* stays in Export. The desktop keeps `Ctrl+S`.
3. **What does a PNG contain by default?** The whole page, or what is on screen?
   Recommendation: **the whole page**; the screen is one tap away.
4. **Where does a PNG go by default?** Recommendation: **the gallery**, in
   `Pictures/draw`, with *Share* beside it.
5. **Where do the drawings live?** Inside the app they need no permission, but
   Android deletes them when draw is uninstalled. In a folder you choose they
   survive, with one more step at first use. Recommendation: **inside the app
   first**, with *Save a copy to a folder* for backup; a chosen folder later.
6. **One Shapes button in landscape?** Five buttons still fit, but only just: the
   zoom button must leave the dock and nothing can be added later. One button
   costs one more tap to change shape. Recommendation: **one button**.
7. **What does Back do on the canvas?** Recommendation: **go to the Drawings
   screen**; Back again leaves draw. Until D2 exists, it leaves draw.

## Ideas

## Drawings and files

### D1 Storage and autosave that work on Android

- **Value** — 5. Today every drawing is lost when the app ends.
- **Problem** — A1, A2, A3, and the reason behind B1.
- **In use** — Nothing to press. The drawing is saved when a stroke settles and
  when the app goes to the background, and it is there when draw opens again.
- **Size** — M. Give `paths.rs` the folders that `AndroidPaths` already works out,
  save to the drawing's own file, load it at start.
- **Cost** — Start-up: reads one file; frame time: none, the write is on a thread;
  binary: none.
- **Risk** — low. The path logic exists and is tested; only the wiring is missing.
- **Extends** — [[Crash recovery]], [[Touch interface#Limits]].
- **Dependency** — None.
- **Budgets** — The snapshot copy must stay inside [[ADR-T24-5 Redraw budgets]].

### D2 Drawings screen

- **Value** — 5. Without it, draw on the tablet is a single drawing.
- **Problem** — A4.
- **In use** — Back from the canvas. Cards with a preview, name and date; *New
  drawing*; a menu on each card to rename, duplicate or delete.
- **Size** — L. A new screen, previews and file operations.
- **Cost** — Start-up: none when the last drawing opens first; frame time: previews
  are made once and kept; binary: small.
- **Risk** — medium. It is the first screen that is not the canvas, and draw's
  principle is "no files to manage" ([[Home]]); it must stay out of the way.
- **Extends** — [[Touch interface]].
- **Dependency** — None. Needs D1.
- **Budgets** — Idle CPU: previews must not be redrawn while idle.

### D3 Drawing menu on the name

- **Value** — 4. One known place for everything about the drawing.
- **Problem** — A5, E1, E2, E3.
- **In use** — Tap the name at the start of the dock: rename, new, duplicate, all
  drawings, fit to screen, settings, gestures, all commands. *Clear page* moves to
  the eraser's options and the Pages panel.
- **Size** — M. A panel, and a name for each drawing.
- **Cost** — Start-up: none; frame time: none; binary: small.
- **Risk** — low. It uses the panels that exist.
- **Extends** — [[Touch interface]]; replaces the quick actions of `⋯`.
- **Dependency** — None. *All drawings* needs D2.
- **Budgets** — None at risk.

### D4 Open and receive files from other apps

- **Value** — 3. Opens a `.draw` file made on the computer; receives a photo of a
  problem.
- **Problem** — A6.
- **In use** — In Files, tap a `.draw` file; in the gallery, *Share* → draw.
- **Size** — M. Manifest entries, reading the incoming file in the activity.
- **Cost** — Start-up: none; frame time: none; binary: none.
- **Risk** — medium. The file comes from another app and must be treated as
  damaged until proven good. `.draw` has no registered file type, so Files may not
  always offer draw.
- **Extends** — [[Background image layer]].
- **Dependency** — None. Shares code with [[T232 Stroke times and session mode]].
- **Budgets** — None at risk.

## Exporting

### X1 Export menu

- **Value** — 5. Answers "what am I exporting, and where does it go?" before the tap.
- **Problem** — B3, B5, E2.
- **In use** — Tap *Export*. Choose what (this page, what is on screen, the
  selection, all pages), the format (PNG, SVG, `.draw`) and the background. The
  preview shows the result. Then choose where.
- **Size** — M. The panel, plus rendering a whole page to an image, as the
  selection already is.
- **Cost** — Start-up: none; frame time: one longer frame when exporting; binary:
  small.
- **Risk** — low. Both renderers exist.
- **Extends** — [[PNG export#Limits]].
- **Dependency** — None.
- **Budgets** — A large page needs a size limit, like the selection image has.

### X2 Gallery, folder and share

- **Value** — 5. The three ways a file leaves an app on Android.
- **Problem** — B1, B4, C3.
- **In use** — *Save to gallery* writes to `Pictures/draw`. *Save to folder…*
  opens Android's file picker. *Share…* opens Android's share screen.
- **Size** — M. A few Java methods in `DrawActivity`, connected to `SafQueue`.
- **Cost** — Start-up: none; frame time: none; binary: none.
- **Risk** — medium. New bridge between Java and Rust. The gallery needs no
  permission from Android 10 on; Android 8 and 9 must use the file picker instead.
- **Extends** — [[ADR-T229-1 Android Platform backend and lifecycle]], decision 5.
- **Dependency** — None. Sharing a saved image can use its gallery address;
  sharing an SVG or a `.draw` needs a small file provider of our own, because
  the usual one is part of AndroidX.
- **Budgets** — None at risk.

### X3 Result messages

- **Value** — 5. Ends the "did it work?" question for every action.
- **Problem** — B2, E3, G5.
- **In use** — A message at the bottom for a few seconds: "Saved to
  Pictures/draw" with *Share*; "Page cleared" with *Undo*; "Could not save:
  storage is full" with *Try again*.
- **Size** — S. One overlay element with a timer.
- **Cost** — Start-up: none; frame time: overlay only; binary: none.
- **Risk** — low.
- **Extends** — [[Touch interface]].
- **Dependency** — None.
- **Budgets** — Idle CPU: one wake-up to hide it, no animation loop.

## Bringing things in

### N1 Insert menu

- **Value** — 4. Writing over a photo or a worksheet is a main reason to use a pen.
- **Problem** — C1.
- **In use** — Tap `+`: photo, camera, image file, PDF, paste. The images are those
  of I1 and I2, the PDF is L1.
- **Size** — M. The panel, Android's photo picker, decoding.
- **Cost** — Start-up: none; frame time: one upload; binary: see *Dependency*.
- **Risk** — medium. Photos are usually JPEG and draw only reads PNG. Android can
  convert them on the Java side, which needs no new crate.
- **Extends** — [[Background image layer#Limits]].
- **Dependency** — None. Each entry appears when its idea is built.
- **Budgets** — Images over the background's size limit must be scaled down first.

### N2 System clipboard

- **Value** — 4. Copy a formula out, paste a statement in.
- **Problem** — C2, C3.
- **In use** — *Copy* and *Paste* work with other apps. *Copy image* is in the
  selection's `⋯` and in Export.
- **Size** — S. Two calls in the activity for text; images reuse X2's provider.
- **Cost** — Start-up: none; frame time: none; binary: none.
- **Risk** — medium. Android shows a notice when an app reads the clipboard, so
  draw may read it only when *Paste* is tapped.
- **Extends** — [[Touch interface#Limits]].
- **Dependency** — None. Images need X2.
- **Budgets** — None at risk.

### N3 Canvas menu on a long press

- **Value** — 3. Paste goes where the finger is.
- **Problem** — C4.
- **In use** — Hold a finger on the canvas: paste here, select all, insert image.
  On a locked shape: unlock this one, instead of unlocking everything.
- **Size** — M. A new gesture that must not disturb panning.
- **Cost** — Start-up: none; frame time: none; binary: none.
- **Risk** — medium. A resting hand must not open it. It is `G3` of
  [[Tablet interaction proposal]], set to `later` there; C4 is the new reason.
- **Extends** — [[Touch interface]].
- **Dependency** — None.
- **Budgets** — One wake-up for the hold time.

## Pages

### P1 Pages panel with previews and actions

- **Value** — 3. Find a page by looking at it.
- **Problem** — G1, G2.
- **In use** — Tap the page button: previews, and for each page *Export*, *Change
  background* and *Clear*.
- **Size** — M. Small previews; the minimap already draws an overview.
- **Cost** — Start-up: none; frame time: previews made when the panel opens;
  binary: none.
- **Risk** — low. The actions on pages come with L2.
- **Extends** — [[Touch interface]].
- **Dependency** — None.
- **Budgets** — Opening the panel must stay under 16 ms, or fill in the previews
  one by one.

## Tools and settings

### O1 Settings that are remembered

- **Value** — 4. A left-handed user sets it once.
- **Problem** — G3, E1, E2.
- **In use** — *Settings* in the drawing menu: what a finger does, where the dock
  is, which hand, anti-tremor, dots. Full sentences instead of one-word buttons.
- **Size** — M. A panel and a small settings file.
- **Cost** — Start-up: reads one small file; frame time: none; binary: small.
- **Risk** — low. A damaged file falls back to the defaults.
- **Extends** — [[Touch interface]].
- **Dependency** — None. Needs the folder from D1.
- **Budgets** — None at risk.

### O2 A command list for touch

- **Value** — 3. Keeps every command reachable without crowding the menus.
- **Problem** — E4, E5.
- **In use** — *All commands* in the drawing menu: a list by group. Tapping the
  search field opens the keyboard. Shortcuts appear only when a keyboard is attached.
- **Size** — S. The list exists; open the keyboard and hide the keys.
- **Cost** — Start-up: none; frame time: none; binary: none.
- **Risk** — low.
- **Extends** — [[ADR-T111-1 Command palette as a modal editor state]].
- **Dependency** — None.
- **Budgets** — None at risk.

### O3 Tool options on a second tap

- **Value** — 4. Options appear next to the tool they change.
- **Problem** — E6, E7, E8.
- **In use** — Tap the tool in use again. Pen: width and anti-tremor. Shapes: the
  shapes with names, *Keep proportions*, *Number the shapes*, rows and columns for
  the grid. Eraser: *Clear page*. *Fill* sits with the shapes.
- **Size** — M. Splits the Style panel by tool.
- **Cost** — Start-up: none; frame time: none; binary: none.
- **Risk** — low. A second tap does nothing today, so no habit breaks.
- **Extends** — [[Touch interface]].
- **Dependency** — None.
- **Budgets** — None at risk.

### O4 Gesture guide

- **Value** — 2. Read once, but nothing else teaches the gestures.
- **Problem** — E9.
- **In use** — *Gestures* in the drawing menu: one screen with pen and finger
  gestures. Never shown by itself.
- **Size** — S. A static panel.
- **Cost** — Start-up: none; frame time: none; binary: small.
- **Risk** — low.
- **Extends** — [[Touch interface]].
- **Dependency** — None.
- **Budgets** — None at risk.

### H1 Back closes the topmost layer

- **Value** — 4. Back is Android's way out of anything.
- **Problem** — G4.
- **In use** — Back closes the keyboard, then the menu, then the selection. On the
  bare canvas it follows decision 7.
- **Size** — S. Map the key and send it to the layer on top.
- **Cost** — Start-up: none; frame time: none; binary: none.
- **Risk** — low.
- **Extends** — [[Touch interface]].
- **Dependency** — None.
- **Budgets** — None at risk.

## Images and PDF

The second round. Two activities, from start to end:

**Solving a list.** Open the PDF from the Drawings screen, or share it to draw
from WhatsApp or Files. Choose the pages; all are ticked. draw creates a drawing
named after the file, one page per PDF page. Write on the page or beside it: every
page is still an endless canvas, so there is room for the working next to the
questions. `‹ 3/12 ›` moves on. A blank page can go between two PDF pages.

**Writing on an image.** Tap `+`, choose a photo or take one. On an empty page it
fills the page and is locked, so the pen writes at once. On a page in use it
arrives selected, to be moved, resized and cropped. *Lock* pins it.

What the code and Android say about it:

| Fact | Consequence |
|------|-------------|
| Android draws PDF pages itself ([PdfRenderer](https://developer.android.com/reference/android/graphics/pdf/PdfRenderer), since Android 5) | [[T233 PDF pages as backgrounds]] planned to ship pdfium; the tablet does not need it. The desktop shows the pages too, because the drawing stores them as images |
| Six pages is a constant, and the reader refuses a higher page number (`PAGE_COUNT`, `editor.rs`) | L2 needs version 2 of the file format. [[ADR-T108-1 The draw file format and its promise]] allows it: new builds read old files, old builds refuse new ones with a message |
| Every image is kept uncompressed in memory (`background.rs`): about 9 MB for an A4 page at 150 dpi | A 40-page list would need about 350 MB. Only the pages near the current one may stay uncompressed |
| Saving writes the whole file, images included | With a large PDF, each autosave would rewrite all of it. The spec step must measure this and, if needed, keep the images in files of their own inside the app |
| draw reads only PNG; Android reads JPEG, WebP and HEIF ([formats](https://developer.android.com/media/platform/supported-formats)) | Android converts on the way in, so no new crate. Photos are scaled down first, because a photo as PNG is large |
| The ink is made for a dark canvas (`theme.rs`), and PDF pages are white | Dark paper, decision 11. The original image is kept, so the switch loses nothing. How an export looks on white paper is for the spec step |
| One image per page, always at the back (`Document::background`) | I1 makes images ordinary objects. An old background becomes a locked image at the back |

### L1 Open a PDF and write on it

- **Value** — 5. The main use of the tablet, by the owner's words.
- **Problem** — C1, and the reason for [[T233 PDF pages as backgrounds]].
- **In use** — *Open PDF* on the Drawings screen or in Insert, choose the pages,
  write. Text in the PDF stays readable when you zoom in.
- **Size** — M. The Java side draws the pages; a chooser; the pages become locked
  images.
- **Cost** — Start-up: none; frame time: one upload per page change; binary: none.
- **Risk** — medium. Memory and file size, as in the table. A PDF with a password
  can only be opened from Android 15 on; before that, draw says so.
- **Extends** — [[Background image layer#Limits]]; replaces the pdfium plan of
  [[T233 PDF pages as backgrounds]] on Android.
- **Dependency** — None. Needs D1, D2 and L2. Opening a PDF on the desktop stays
  out: that would need a library and an ADR.
- **Budgets** — Changing page must stay under 16 ms, so neighbours load ahead.

### L2 As many pages as the list has

- **Value** — 5. A list rarely fits in six pages.
- **Problem** — G1, G2, and the six-page limit.
- **In use** — A new drawing starts with one page. `‹ 3/12 ›` moves between pages;
  tapping the number opens the Pages panel: add a blank page after this one,
  duplicate, move, clear, delete, each with *Undo*.
- **Size** — L. The page model, file version 2, the panel, and the desktop strip.
- **Cost** — Start-up: only the current page is prepared; frame time: none;
  binary: none.
- **Risk** — medium. It touches the file format and the desktop. There, `Alt+1` to
  `Alt+6` and the six buttons keep working for the first six pages; how to reach
  the others is for the spec step.
- **Extends** — [[Touch interface]]; amends [[ADR-T108-1 The draw file format and its promise]].
- **Dependency** — None. Needs an ADR for the format.
- **Budgets** — Undo of a deleted page keeps its image in memory; count it in the
  undo limit.

### L3 Export the annotated PDF

- **Value** — 3. Hands in a list, or prints it.
- **Problem** — B4, for lists.
- **In use** — *PDF* as one more format in Export: all pages in one file.
- **Size** — L. Either draw's own PDF writer or Android's, plus the ink as vectors.
- **Cost** — Start-up: none; frame time: none, it runs on a thread; binary: small.
- **Risk** — medium. Keeping the original text of the PDF selectable is much
  harder than exporting pages as images.
- **Extends** — [[PNG export#Limits]].
- **Dependency** — None, or one with an ADR; to decide if it is accepted.
- **Budgets** — None at risk.

L1 keeps the name of the PDF and the page number with each page, so that L3 stays
possible for lists started before it exists.

### I1 Images you can move, resize and crop

- **Value** — 5. A photo of one question beside the working, or three on a page.
- **Problem** — C1.
- **In use** — Select the image: drag to move, corners to resize without
  distortion, *Crop* with a handle on each side, *Lock*. The eraser never removes
  an image.
- **Size** — L. A new kind of shape: model, file format, drawing, export, select.
- **Cost** — Start-up: decodes the images of the first page; frame time: one
  textured rectangle per image; binary: none.
- **Risk** — medium. It touches every place that handles shapes. Best done in the
  same file version as L2.
- **Extends** — [[Background image layer]].
- **Dependency** — None. Needs an ADR for the format.
- **Budgets** — Undo and copies share the image data instead of repeating it.

### I2 Any photo, and the camera

- **Value** — 4. Photos are JPEG or HEIF, never PNG.
- **Problem** — C1, A6.
- **In use** — *Take a photo* in Insert opens the camera app; any image Android can
  read works, also when shared from another app.
- **Size** — M. Conversion, rotation and scaling on the Java side.
- **Cost** — Start-up: none; frame time: none; binary: none.
- **Risk** — medium. Photos carry their rotation as a note that must be respected,
  and receiving the camera's file needs the file provider of X2.
- **Extends** — [[Background image layer#Limits]].
- **Dependency** — None.
- **Budgets** — Images are scaled down to the texture limit before they reach Rust.

## Later: a study mode

Not part of this proposal, and it gets its own when the time comes. The owner's
idea: organise lists and studies, tick the questions already done, follow a study
plan, and simulate an exam with time measured.

What the tasks from this proposal should do so as not to get in its way:

- L1 keeps where each page came from (file and page number), so a question can be
  tied to a place in a list.
- D2 keeps the drawings in a way that can later be grouped.
- [[T232 Stroke times and session mode]] records the times of the strokes, which
  is what measuring time per question needs. It should come before lists are used
  a lot: strokes made without times stay without them.

## Tasks

In the order of the build. Each one starts from the one before it, because almost
all of them touch the same interface files. The first batch goes up to images and
PDF; the second waits until the owner has tried the first on the tablet.

| Id | Task | Idea | Batch |
|----|------|------|-------|
| T240 | [[T240 Storage and autosave on Android]] | D1 | first |
| T241 | [[T241 Result messages]] | X3 | first |
| T242 | [[T242 Files out of the app on Android]] | X2 | first |
| T243 | [[T243 Whole-page image]] | X1 | first |
| T244 | [[T244 Export menu]] | X1 | first |
| T245 | [[T245 Back closes the topmost layer]] | H1 | first |
| T246 | [[T246 Drawings on disk]] | D2 | first |
| T247 | [[T247 Drawings screen]] | D2 | first |
| T248 | [[T248 Drawing menu on the name]] | D3 | first |
| T249 | [[T249 Any number of pages in a drawing]] | L2 | first |
| T250 | [[T250 Page operations]] | L2, P1 | first |
| T251 | [[T251 Page buttons and Pages panel]] | P1, L2 | first |
| T252 | [[T252 Page images in memory and dark paper]] | L1 | first |
| T253 | [[T253 PDF pages from Android]] | L1 | first |
| T254 | [[T254 Solve a list in PDF]] | L1 | first |
| T255 | [[T255 Images as shapes]] | I1 | first |
| T256 | [[T256 Draw and export images]] | I1 | first |
| T257 | [[T257 Resize and crop images]] | I1 | first |
| T258 | [[T258 Photos and the camera]] | I2 | first |
| T259 | [[T259 Insert menu]] | N1 | first |
| T260 | [[T260 Settings that are remembered]] | O1 | second |
| T261 | [[T261 System clipboard on Android]] | N2 | second |
| T262 | [[T262 Tool options on a second tap]] | O3 | second |
| T263 | [[T263 Canvas menu on a long press]] | N3 | second |
| T264 | [[T264 Open and receive files from other apps]] | D4 | second |
| T265 | [[T265 Command list for touch]] | O2 | second |
| T266 | [[T266 Gesture guide]] | O4 | second |

## Left out

- **Folders, tags, search and sync** — more than a scratch canvas needs.
- **Editing the PDF itself, forms and text search in a PDF.**
- **Rotating an image by hand** — photos arrive upright; add it if it is missed.

## Sources

- [Media in shared storage](https://developer.android.com/training/data-storage/shared/media)
  and [scoped storage](https://developer.android.com/training/data-storage): no
  permission is needed to add images from Android 10 on.
- [App-specific files](https://developer.android.com/training/data-storage/app-specific):
  removed when the app is uninstalled.
- [Documents and the system picker](https://developer.android.com/training/data-storage/shared/documents-files):
  files saved this way survive an uninstall.
- [Sharing](https://developer.android.com/training/sharing/send) and
  [FileProvider](https://developer.android.com/reference/androidx/core/content/FileProvider).
- [PDF pages](https://developer.android.com/reference/android/graphics/pdf/PdfRenderer).
- [Photo picker](https://developer.android.com/training/data-storage/shared/photo-picker).

Not confirmed in these pages, to check in the tasks' spec steps: sharing an image
by its gallery address, the notice Android shows when the clipboard is read, and
whether Android applies a photo's rotation by itself.
