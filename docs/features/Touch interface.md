---
title: Touch interface
task: "[[T231 Touch interface]]"
adrs: ["[[ADR-T231-1 Adaptive tablet touch interface and overlay routing]]", "[[ADR-T234-1 Android rotation and EGL surface resize]]", "[[ADR-T236-1 Android IME bridge and TeX accessory bar]]", "[[ADR-T247-1 The drawings screen is a layer of the tablet shell]]", "[[ADR-T257-1 Cropping is a mode of the shell]]", "[[ADR-T260-1 Settings file and panel]]", "[[ADR-T261-1 The clipboard is described first and read on paste]]", "[[ADR-T262-1 Tool options in dock popovers]]", "[[ADR-T263-1 Finger hold timer]]", "[[ADR-T264-1 Files from other apps are copied and judged by content]]", "[[ADR-T282-1 The shell grabs an end of the text selection]]"]
tutorial: "[[Touch interface]]"
shortcuts: []
tags: [feature]
---

# Touch interface

## What it does

On Android tablets (and on desktop when started with `--tablet-ui`), `draw`
replaces the 32 px desktop toolbar with an adaptive, touch-sized floating
interface. Every command needed without a keyboard — drawing tools, colours,
stroke width, smoothing, snap/grid helpers, undo/redo, page switching,
background info, selection actions, file save/export, and layout edge controls
— is reachable through density-scaled `48 dp` touch targets while leaving the
desktop UI unchanged when tablet mode is off.

## How to use

| Action | Touch / CLI path |
|--------|------------------|
| Preview tablet UI on Linux or Windows | `draw --tablet-ui [file.draw]` |
| Switch drawing tools | Tap a tool button on the floating dock ; in the wide top dock the five shapes share one button that shows the last one used (tap it to use that shape, tap it again for the **Shapes** popover), and Medium and side docks have a **Shapes** button |
| Pick a colour | Tap a colour dot or open the **Style** popover, which has only the colours |
| Change the options of a tool | Tap the tool in use again; a third tap closes the panel. **Pen**: width and anti-tremor. **Eraser**: **Clear the ink on this page** (locked shapes stay; the message has **Undo**). **Shapes**: the shapes with names, **Fill**, the width, **Keep proportions** and **Number the shapes** for rectangles and ellipses, and columns and rows for the grid. Text and Select have no options |
| Erase | Drag with the eraser tool, the pen's button or its eraser end: a circle at the tip shows what is erased, wider the faster you move ([[Editing tools]]) |
| Erase without changing tool | With the pen tool, scribble back and forth over it and lift the pen; one **Undo** brings it back ([[Editing tools]]) |
| Undo / redo | Tap **Undo** / **Redo** on the dock (in addition to T230 two/three-finger tap gestures) |
| Change page | Tap `‹` or `›` of the `‹ 3/12 ›` in the bottom corner opposite the writing hand; they stop at the first and last page |
| See and manage the pages | Tap the number to open the **Pages** panel: a preview of every page, opened at the current one; tap a card to show it, or **Blank page** at the end to add one. The footer has **Dots on the canvas** and, when the page has one, **Remove the background image** |
| Act on one page | Tap `⋯` on its card: **Blank page after**, **Duplicate**, **Move earlier**, **Move later**, **Export this page**, **Clear the page**, **Delete page**. Clear and delete offer **Undo** |
| Reset zoom, fit view, or pin the minimap | In the wide top dock, tap the zoom pill to open the **Zoom** popover (`Reset`, `Fit`, `Minimap`); other docks have no zoom pill, so use **Fit** or **Reset view** in the command list |
| Export the drawing | Tap **Export** on the dock, choose what (**This page**, **On screen**, **Selection**) and the format (**PNG**, with optional **Transparent background**, **SVG** or **.draw**), then **Save to gallery** (PNG only), **Copy image** (PNG only), **Save to folder…** or **Share…** |
| Bring in a photo, an image or PDF pages | Tap **+** on the dock, just before **Export**: **Photo** (gallery), **Take a photo**, **Image file** (PNG, JPEG, WebP, HEIF), **PDF** (choose which pages; *This drawing* is ticked) or **Paste** (the row says what there is: *Copied shapes*, *Text* or *Image*; disabled with nothing to paste) |
| Paste from another app (Android) | Copy text or an image there, then tap **Paste** in **+** or in the `⋯` of the selection bar, or press `Ctrl+V`. The newest copy wins, from `draw` or from the other app. Text becomes a text shape in the middle of the view; an image arrives like one from **+**. With a text open, **Paste** puts text at the cursor |
| Copy to another app (Android) | **Copy** or **Cut** also gives other apps the text of the selected text shapes, one per line. For a picture of the selection, tap `⋯` and then **Image**; for the page or the screen, use **Copy image** in **Export** |
| Open a file from another app (Android) | In the other app, open a PDF, an image or a `.draw` file and choose `draw`; a PDF or an image can also be shared to it. A **PDF** opens the page chooser with *New drawing* ticked; an **image** starts a new drawing, locked on its first page, with the pen ready; a **`.draw`** is copied into the drawings of `draw` and opened, and the file of the other app never changes. The open drawing is saved first |
| Write on a photo | On an empty page (no shape, no background) the image fills the view, locked, with the pen ready; **Move it** in the message unlocks and selects it. On a page in use it arrives selected, a third of the view wide, or as tall as the view if it would not fit. One **Undo** removes it |
| Open the canvas menu (Android) | Hold one finger still on the canvas for half a second: **Paste here** (centred at the finger; dim with nothing to paste), **Select all** and **Insert image** (the photos). On a locked shape or image, **Unlock this shape** or **Unlock this image** comes first: it frees and selects only that one, as one undo step. A finger that draws leaves no dot. A tap outside, `Escape` or **Back** closes it |
| Act on the current selection | Select one or more shapes to show the floating **selection bar** (`Duplicate`, `Copy`, `Cut`, `Colour`, `Lock`, `Delete`, and `⋯` overflow for Paste, Image (copies a picture of the selection), Select All, Z-order, Align, and Distribute) |
| Resize a selection with finger or stylus | Drag any corner resize handle (enlarged `48 dp` hit area with `18 dp` visual handles in tablet mode). The opposite corner stays, an image keeps its proportions, and one drag is one undo. A finger takes the corners of a selected image also when `Finger draws` is off |
| Act on a selected image | With one image selected, the selection bar has `Duplicate`, `Copy`, **Crop**, **Dark paper**, `Lock`, `Delete` and `⋯`. **Dark paper** shows as on while the image is dark |
| Crop an image | Tap **Crop**: the whole image shows, with what is cut dimmed. Drag the four side handles, then **Done** (`Enter`) applies it as one undo step. **Whole image** brings back everything; **Cancel**, `Escape` or **Back** leave the image as it was. Two fingers still pan and zoom |
| Unlock an image | With the select tool, tap a locked image and then **Unlock** in the message: it unlocks that image and selects it. Drawing over a locked image just draws |
| Read what an action did | A message at the bottom reports a failed save, a cleared or deleted page, PNG and SVG exports and the *Undone* / *Redone* finger gestures; its button, when there is one, is **Undo** or **Try again**. An export from the panel says where it went or why it failed; a cancelled one says nothing |
| Open the drawing menu | Tap the name of the drawing at the start of the dock (an icon in split screen, on a side dock and where there is no room): **Rename** (the row with the name), **New drawing**, **All drawings**, **Duplicate** (needs a file; the open drawing stays open), **Fit to screen**, **Settings**, **Gestures** and **All commands**. Under the name it says *Saved*, or why it is not saved, with **Try again**; there is no Save button |
| Change the settings | **Settings** in the drawing menu: **A finger on the canvas** (*Moves the page* or *Draws*), **Dock position** (*Top*, *Left*, *Right*), **Writing hand** (*Right*, *Left*), **Anti-tremor** (*Off* to *High*), **Dots on the canvas** and **Snap to other shapes**. A tap applies at once; **Done**, a tap outside, `Escape`, `Enter` or **Back** closes the panel. The six are remembered when `draw` closes |
| See what the pen and the fingers do | **Gestures** in the drawing menu lists each gesture with a short sentence. The **One finger** row says what a finger does now, and **Back** is listed only on Android. Drag to scroll when it does not fit; **Done**, a tap outside, `Escape`, `Enter` or **Back** closes it. It never opens by itself |
| Run any command by touch | **All commands** in the drawing menu: one list with a heading for each group (**Tools**, **Style**, **Edit**, **View**, **Helpers**), dragged with the finger, with `48 dp` rows (`SaveFile`, `ExportView`, `ExportSvg`, `ClearAll` and `UnlockAll` are commands here); tap outside to dismiss |
| Search the commands | Tap the search field to open the soft keyboard (the list opens without it) and type: only the groups with a match stay. The list ends above the keyboard. With no keyboard attached, the search key of the soft keyboard only closes it; **Back** closes it and then the list |
| See the shortcut of a command | Attach a keyboard: the rows show their shortcuts and one is highlighted, which `Enter` runs. With none attached there are no shortcuts and no highlight |
| Move the dock edge or mirror for left-handed use | Drag the dock grip handle toward the `Top`, `Left`, or `Right` edge, or choose **Dock position** and **Writing hand** in **Settings** |
| Close what is on top (Android) | Press **Back** or make the Back gesture: each one closes one thing, in this order: keyboard, command list, settings, gesture guide or shortcut sheet, rename field or crop of an image, bar of the selected text, text selection, text block (the text stays), sub-menu, menu, a message's button, selection. On the bare canvas it saves and opens the **Drawings** screen; there it closes the rename field or card menu, then a message, and then `draw` goes to the background |
| Type text or TeX | With the **Text** tool, tap the canvas or a text block with the pen or a finger (while this tool is active one finger acts like the pen; two still pan and zoom). On Android the soft keyboard opens; tap the canvas again if you dismissed it |
| Select text | In an open text, drag over it with a finger or the pen, or double tap a word (triple tap for the line). Drag the handles at its ends to change it; one can pass the other. The bar over it has **Cut**, **Copy**, **Paste** and **Select all**; typing or a suggestion of the keyboard replaces the selection |
| Paste or select all with nothing selected | Tap the caret: a short bar shows **Paste** and **Select all**; tap it again to hide the bar |
| Insert TeX symbols while typing | Use the bar above the keyboard: `$`, `$$`, `\`, `{ }`, `^`, `_`, `\frac`, `\sum`, `\int`, `αβ` (more symbols, and the keys that do not fit), `A−` / `A+`, Paste, **Cancel** and **Done** |
| Find, open or start a drawing (Android) | Press **Back** on the canvas: cards show preview, name, date and pages, newest first, the open one ringed. Tap a card to open it, or **New drawing** for an empty one with the pen; drag to scroll |
| Rename, duplicate or delete a drawing | Tap `⋯` on its card. **Rename** opens a text field (`Enter` confirms, `Escape` cancels; empty and taken names are refused); the message after **Delete** has **Undo** |
| Collapse the dock out of the way | Tap the collapse toggle on the dock to shrink it to a floating corner pill inside the safe area |

## How it works

- **Activation (`src/shell/options.rs`, `src/shell/app.rs`):** `Options::tablet_ui`
  parses the standalone `--tablet-ui` flag (default `false` on desktop,
  refusing any value). `tablet_ui_enabled` returns `true` by default on
  `#[cfg(target_os = "android")]` and equals `options.tablet_ui` on desktop.
  When disabled, `app.rs` routes exclusively through the unchanged desktop
  `src/shell/toolbar.rs` and `command_palette::draw`.
- **Density-scaled targets & enlarged handles (`src/shell/tablet_ui.rs`,
  `src/shell/app.rs`):** `TouchMetrics::for_dpi` sanitizes non-finite or
  non-positive density scales to `1.0`, enforces `MIN_TARGET_DP = 48.0` and
  `MIN_GAP_DP = 8.0`, and converts dp lengths to physical pixels with
  `to_physical_px`. `hit_selection_handle` tests a `48 dp × 48 dp` box around
  each corner returned by `Editor::selection_handles()`; in tablet mode,
  `dispatch_with_shell` snaps a matching `PointerDown` to the handle centre so
  `draw-core` starts corner resizing without inflating desktop's `10 px` hit
  boxes.
- **Crop and locked images (`src/shell/image_edit.rs`, `src/shell/app.rs`):**
  the pending crop is a `CropEdit` in `TabletShell`, so the document changes only
  on **Done**, by `Editor::crop_image`. While it is open it takes every event but
  resize and scroll, and replaces the dock, the page buttons and the selection
  bar. `Crop::whole_box` and `Crop::shown_box` keep the scale, and the image data
  is never cut. A tap on a locked image makes a `Message::image_locked`, whose
  button calls `Editor::unlock_image`.
- **Safe insets & Android gesture exclusion (`src/shell/tablet_ui.rs`):**
  `safe_rect` clamps `draw_sys::android::lifecycle::SafeInsets` against the
  viewport (sanitizing negative, non-finite, or overlapping insets), and every
  dock, popover, selection bar, page buttons, Pages panel, and touch palette clamps strictly
  inside it. `system_gesture_exclusion_rects` produces physical-pixel
  `GestureExclusionRect` entries for pen writing bands and side-docked grip
  handles, capped at Android's `200 dp` per vertical edge.
- **Adaptive floating dock, popovers & selection bar
  (`src/shell/tablet_ui.rs`):** `SizeClass::from_width_dp` reflows across
  `Expanded` (`>= 840 dp`), `Medium` (`600–839 dp`), and `Compact` (`< 600 dp`)
  widths, while `DockEdge::{Top, Left, Right}` and `Handedness` orient and
  mirror controls (with `snap_dock_edge` for grip drags). Mutually exclusive
  popovers (`Style`, `Pen`, `Eraser`, `Shapes`, `Zoom`, `Export`, `Drawing`, `Insert`) keep the canvas unobstructed.
  `layout_selection_bar` floats above (or
  flips below) the selection bounds when selection is non-empty and no drag,
  text edit, or palette is active.
- **Tool options (`src/shell/tool_options.rs`):** `panel_of` names the popover of
  a tool and `layout` places its labels and controls; `tablet_ui.rs` anchors,
  draws and routes it like the other popovers. *Keep proportions* is a flag of
  the shell: `keep_proportions` sets `shift` on the pointer events of Rectangle
  and Ellipse before the editor gets them. It is off at start and not saved
  ([[ADR-T262-1 Tool options in dock popovers]]).
- **Page buttons (`src/shell/tablet_ui.rs`):** `layout_page_buttons` puts
  `‹ n/m ›` in a bottom corner inside the safe area, moved inward beside the
  dock and above the minimap when they would meet. They hide while the TeX bar
  shows, and a result message goes above them.
- **Pages panel (`src/shell/pages_panel.rs`):** the panel takes every event
  while open and only returns a `PagesRequest`, which `app.rs` runs. Cards go
  in 3 columns, 2 in a window of 540 dp or less. `PagePreviews` makes at most
  one preview per frame, for a card in view, and keeps up to `KEPT_PREVIEWS`
  (64) of them by `PageStamp` (`draw-core`), which is new only when the content
  of a page changes, so a moved page keeps its preview. *Remove the background
  image* stays in the footer until images are shapes
  ([[T255 Images as shapes]]).
- **Touch command palette (`src/shell/command_palette.rs`):** Layers
  `PaletteCategory`, `TouchPaletteState`, `touch_layout`,
  `route_touch_palette`, and `draw_touch` on top of `CommandPalette`. The
  commands go under one heading per `PaletteCategory`, and a group with no match
  shows none. Vertical finger drags exceeding `8 dp` scroll clamped to
  `0.0..=max_scroll` without firing a row tap; a new query goes back to the top;
  tapping outside dispatches `Command::Cancel`; all keyboard events return
  `TouchPaletteRoute::Ignored`, so the editor handles them as on desktop, except
  `Enter` while searching with no keyboard attached.
- **Keyboard of the command list (`src/shell/app.rs`,
  `crates/draw-sys/src/android/`, `DrawActivity.java`):** a press on the search
  field gives `TouchPaletteRoute::Search`, and `ImeSync` shows the soft keyboard
  while `searching` is set. `above_keyboard` raises the bottom inset to the
  height of that keyboard. `Platform::has_hardware_keyboard` is `true` by
  default; on Android the activity reports it from the configuration, at start
  and on each change. Attaching a keyboard redraws the list.
- **Settings (`src/shell/settings.rs`):** the panel is a layer of the tablet
  shell and takes every event but resize while open. The values stay in
  `TabletShell` and `Editor`; once per loop turn `settings::turn` compares them
  with the values last kept, so a change made with the dock grip, the Pages
  panel or the options of the pen is saved too (during a grip drag, only at its
  end). They go to the file `settings` of the state folder, one `key value` line
  each, and are read at start, after the drawing is restored. Unknown keys are
  ignored; a damaged file gives the defaults and is left as it is until a
  setting changes. The desktop interface never reads or writes it
  ([[ADR-T260-1 Settings file and panel]]).
- **Gesture guide (`src/shell/gesture_guide.rs`):** `rows` builds the list from
  `GuideFacts`. Whether one finger acts comes from `TabletShell::finger_acts`,
  the same value the touch router gets, so the row cannot differ from what a
  finger does. Like the settings, the panel is a layer of the tablet shell and
  takes every event but resize; an arriving file closes it. It has two columns
  from 616 dp of inner width, else one.
- **Overlay pass rendering (`src/shell/app.rs`, `src/shell/tablet_ui.rs`,
  `src/shell/command_palette.rs`):** All tablet chrome renders in the single
  overlay pass through `ui_shapes`, `ui_text`, and `RenderCtx` with Kanagawa
  Dragon theme tokens (no macroquad draw calls, no new crate dependencies).
- **Icons (`src/shell/ui_shapes.rs`):** `icon_triangles` builds every dock,
  popover and selection bar glyph as triangles, with no icon font or SVG
  dependency.
- **Rotation (`crates/draw-sys/src/android/egl.rs`):** `SurfaceResizeState`
  reconciles the window and EGL surface sizes, and each frame clears the whole
  window before drawing the cached document.
- **Result messages (`src/shell/message.rs`, `src/shell/tablet_ui.rs`):** one
  `MessageBoard` holds at most one message, and a new one replaces it.
  `layout_message` keeps it above the bottom inset, the keyboard and the TeX
  bar, and beside or above the dock. It goes away after 4 s, or 8 s when it has
  a button; a failure stays until it is tapped or replaced. The loop wakes once
  to hide it, with no animation. `SaveWatch` reports each failed write once.
- **Export menu (`src/shell/export_menu.rs`, `src/shell/app.rs`):** the panel
  state is pure: which controls are enabled, the file name (from the drawing and
  the page) and the result message. A destination makes an `ExportRequest`; after
  the next drawn frame `app.rs` produces the bytes and hands them to
  `Platform::request_file`. A platform without file requests (desktop with
  `--tablet-ui`) writes all four destinations to the files folder, and
  `export::write_named` never replaces a file.
- **Insert menu (`src/shell/insert_menu.rs`, `src/shell/app.rs`):** a choice
  only sets a request in `TabletShell`. `ImageDesk` asks the platform for the
  image, reads the PNG as soon as it comes, and keeps it until no gesture, text,
  crop or Drawings screen is in the way; then `Editor::insert_image` adds it,
  locked or selected, as one undo step. A failure says why in a message, and
  cancelling says nothing.
- **Canvas menu (`src/shell/canvas_menu.rs`, `src/shell/touch.rs`,
  `src/shell/app.rs`):** a still finger sends no samples, so
  `TouchRouter::menu_hold_deadline_ms` gives the loop one wake-up and
  `tick_menu_hold` opens the menu then
  ([[ADR-T263-1 Finger hold timer]]). A palm, a pen that is near, a second
  finger, or a finger that moves past the slop spends the touch. It does not
  open over an open text, crop, panel, popover or other layer, nor on a handle
  of the selection. While open it takes the taps; another key or a new window
  size closes it and then does its usual work. *Paste here* leaves the world
  point in `TabletShell`: shapes and text are centred there, and `ImageDesk`
  keeps it for an image that arrives later.
- **Files from other apps (`IncomingBridge.java`,
  `crates/draw-sys/src/android/incoming.rs`, `src/shell/incoming.rs`):** the
  bridge takes only `content:` addresses that are not of `draw` itself, and
  copies the file off the main thread to `cache/incoming/<number>`, up to
  256 MiB. `IncomingKind::of` finds the kind from the first bytes, and uses the
  type the other app gave only when they say nothing. `IncomingDesk` waits for a
  gesture and for a running PDF import, closes what is open over the canvas,
  saves the open drawing and hands the file to `PdfDesk`, `ImageDesk` or
  `drawings::import`, which parses a drawing before it writes it under a free
  name. When the open drawing cannot be saved, it stays open and a message says
  so. Each file arrives once, also when the tablet is turned
  ([[ADR-T264-1 Files from other apps are copied and judged by content]]).
- **System clipboard (`crates/draw-sys/src/android/clipboard.rs`,
  `ClipboardBridge.java`, `src/shell/app.rs`):** `Platform::clip_info` gives the
  kind, the owner and the time stamp of the clip from its description only, so
  Android shows no notice. The content is read after **Paste** and nowhere else.
  `Effect::Copied` makes the shell write the text of the copied shapes and
  remember the stamp; at **Paste**, `paste_kind` compares the stamps to find the
  newest copy. A pasted image goes through the image bridge of the insert menu,
  and *Copy image* through the file bridge of the export menu, which puts an
  address of `ShareProvider` in the clip. Linux and Windows have no `clip_info`
  and paste as before
  ([[ADR-T261-1 The clipboard is described first and read on paste]]).
- **Soft keyboard and TeX bar (`DrawActivity.java`,
  `crates/draw-sys/src/android/ime.rs`, `src/shell/tablet_ui.rs`):** a thin
  Java activity forwards keyboard text to `ImeState`, which turns it into
  ordinary input events. `ImeSync` shows and hides the keyboard with text-edit
  mode, `layout_tex_bar` docks the bar above it, and the view pans when the bar
  would cover the text. With `--tablet-ui` the bar also shows on desktop.
- **Text selection (`src/shell/text_selection.rs`):** `handles` hangs a `48 dp`
  target with an `18 dp` drop under the line of each end, so a third tap still
  reaches the line; with no room below, it stands over the line. A press on one
  calls `Editor::grab_text_end`, and until it is lifted other fingers do nothing
  ([[ADR-T282-1 The shell grabs an end of the text selection]]).
  `layout_text_bar` places the bar with the code of the selection bar of shapes,
  inside the safe area and above the keyboard, the TeX bar and its symbols; it
  hides during a drag and under a popover. **Copy** keeps the selection and
  closes the bar. **Back** closes the bar, then the selection, then the text; a
  closed bar returns with another selection or a touch on a handle. The
  clipboard is read only on **Paste**. While text is selected,
  `ImeState::set_selecting` drops the composing text and makes one deletion of
  the keyboard one `Backspace`, however many characters it asks for, so nothing
  beside the selection is lost.
- **Back (`src/shell/back.rs`,
  `crates/draw-sys/src/android/keymap.rs`):** `BackKey` turns a release of the
  Back key into one `Platform::take_back` request and keeps it out of the typed
  keys. `back::topmost` names the layer on top and `back::back` closes it; a
  stroke, a grip drag or a finger on the interface makes Back do nothing. On the
  canvas the drawing is flushed and the drawings screen opens; Back on that
  screen calls `Platform::leave`, which calls `moveTaskToBack`.
- **Drawing menu (`src/shell/drawing_menu.rs`, `src/shell/tablet_ui.rs`):** the
  name button is up to 220 dp wide in landscape and 160 dp in portrait. The width
  depends on the window and not on the text, so the dock does not move after a
  rename. Opening the menu writes what still waits, so *Saved* is true when it
  is shown. Rename opens the field of the drawings screen over the canvas, where
  it takes every event. When the rows do not fit the height, they go in two
  columns.
- **Drawings screen (`src/shell/drawings_screen.rs`, `src/shell/app.rs`):**
  while open it takes every event, so no finger or pen reaches the canvas.
  Input only leaves a `ScreenRequest`, which the loop serves with the
  `DrawingStore` afterwards. `Previews` makes at most one card preview per
  frame with `page_image::thumbnail` and keeps it as a PNG in
  `<state folder>/previews`, named by path, date and size, so it is made again
  only when the file changes.

See [[ADR-T231-1 Adaptive tablet touch interface and overlay routing]],
[[ADR-T234-1 Android rotation and EGL surface resize]] and
[[ADR-T236-1 Android IME bridge and TeX accessory bar]].

## Limits

- That the app sees a keyboard being attached or removed, and the soft keyboard
  over the command list, can only be verified on the tablet.
- With a keyboard attached, the arrows walk the commands in the order of the
  keymap, so the highlight can jump from one group to another.
- Images are not rotated. A cropped image keeps the cut parts in the file, so
  cropping does not make it smaller.
- A tap says that it is locked only on a locked image; on other locked shapes,
  hold a finger to find **Unlock this shape**. The inside of a shape without a
  fill is not a hit: hold on its line.
- The canvas menu is opened by a finger only, never by the pen, so it needs a
  touch screen on Android. **Insert image** places the photo as **+** does, not
  at the finger, and an image pasted on an empty page fills it. The hold and
  the resting hand can only be fully verified on the tablet.
- A window under 600 dp wide has no **Shapes** button: numbering and the grid
  size are in the command list there.
- The export panel writes one page at a time: no all-pages or PDF export, and no
  preview.
- *On screen* has no transparent background: it is the picture on the screen.
- Android does not report whether a shared file was sent, so the message says
  *Sent to the share screen*.
- The radial quick menu (`M5`) is deferred and handwriting-to-TeX (`K2`) was
  rejected in [[T226 Tablet interaction proposal]].
- With the soft keyboard open, the first **Back** only closes the keyboard and
  the text stays open; the next ones close the bar and the selection of the
  text, if any, and then the block. Predictive back is off.
- While a text is open, one finger works on it with every tool: outside the text
  it closes it instead of moving the page. Two fingers still pan and zoom.
- Selecting text has no magnifier. The handles, the bar and the suggestions of
  the soft keyboard can only be fully verified on the tablet.
- Shapes are pasted only in the same `draw`; other apps get their text or a
  picture. The **Paste** row names the kind of the clip, not its words: showing
  them would read the clip before **Paste**.
- After *Copy image*, **Paste** gives that image, even when shapes were copied
  before. A clip with an image and text is pasted as an image.
- On desktop with `--tablet-ui`, *Copy image* writes a PNG to the files folder,
  and **Paste** outside a text takes only shapes copied in `draw`.
- The exchange with other apps, and that Android shows no clipboard notice
  before **Paste**, can only be verified on the tablet.
- Live Android JNI forwarding of `View.setSystemGestureExclusionRects` and
  window `SafeInsets` into `run()` and ergonomic testing on the physical
  Lenovo Tab M11 (TB330FU) are verified on-device after merging the Android
  stack.
- The image picker is Android's. On desktop with `--tablet-ui` the three image
  rows take the PNG files of `image-files` in the files folder, one after
  another.
- Other apps give one file at a time. Android does not know `.draw`, so `draw`
  is also offered for other files of unknown type; opening one gives a message
  and changes nothing. An app that calls a `.draw` something else, such as
  text, does not offer `draw`, and a `.draw` can be opened but not shared to it.
- A file larger than 256 MB is refused. A new drawing made from an image has the
  dated name, not the name of the image.
- Receiving files from other apps can only be fully verified on the tablet. On
  desktop a file is still opened from the command line only.
- In a window under 404 dp wide the dock has no **+**; **Add PDF pages** stays
  in the drawing menu, the images are not reachable there.
- Pages are not reordered by dragging; use **Move earlier** and **Move later**.
- The number of pages on a card can be low for a drawing with blank pages
  between used ones: a version 1 file says only how many pages are written
  ([[ADR-T249-1 Any number of pages and the smallest version that holds them]]).
- The **Pages** panel does not pick pages of a PDF: use **PDF** in **+** or
  **Add PDF pages** in the drawing menu ([[PDF lists]]).
- The open drawing is saved on its own, without **Save**, 2 s after the last
  change and when the app is paused, and it opens again at the next start
  ([[ADR-T240-1 The open drawing is always in a file]]). A pan or zoom alone is
  written only on pause and on exit.
- The **Drawings** screen has no search or sorting, and the desktop interface
  has none. With `--tablet-ui` there is no Back key; **All drawings** in the
  drawing menu opens it.
- Deleted drawings stay in a trash folder for 30 days, but only the **Undo** of
  the message brings one back. A new drawing is called by the UTC day, as in
  `Drawing 22 Dec.draw`. See
  [[ADR-T246-1 A drawing is named by its file and deleted to a trash folder]].
- A message does not offer **Share** yet, and **Copy** and **Cut** show none;
  *Copy image* says *Image copied* ([[T241 Result messages]]).
- On Windows with `--tablet-ui` there is no timed wake, so a message goes away
  at the next event.
- With `--tablet-ui` on Windows the save waits for the first input after the
  2 s, or for exit.
- Saving when Android pauses the app can only be verified on the tablet.
