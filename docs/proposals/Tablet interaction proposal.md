---
title: Tablet interaction proposal
task: "[[T226 Tablet interaction proposal]]"
date: 2026-12-20
status: decided
tags: [proposal]
---

# Tablet interaction proposal

How should `draw` be used on an Android tablet with a stylus and fingers and no
physical keyboard?

`draw` was designed keyboard-first ([[Keymap]], [[ADR-T111-1 Command palette as a modal editor state]],
gesture macros with `Space`, `Shift`, `Alt` and middle/right mouse buttons). On
the target device — a Lenovo Tab M11 (TB330FU, 11-inch 1920×1200, Android 15,
stylus) where the owner currently writes mathematics by hand in Nebo — almost
none of those keyboard paths exist. This proposal surveys 13 pen- and
touch-first apps, inventories every command and interaction entry point in
`draw` today, and scores concrete ideas so that
[[T230 Touch and pen input on Android]] and [[T231 Touch interface]] build from
decided choices rather than guesses.

**Visual prototype:** open [tablet-prototype.html](tablet-prototype.html) in a
browser (or on the Lenovo Tab M11) to inspect the six proposed layouts —
landscape writing, portrait, split-screen, menus & pickers, text & TeX entry,
and the gestures & palm-rejection legend — rendered in `draw`'s own theme
tokens.

**Recommendation:** accept the five foundational ideas in the
[short list](#recommended-short-list) (`P1`, `P3`, `G1`, `G2`, `M1`) together
with their immediate companions (`P2`, `P4`, `T1`, `T2`, `M2`, `M3`, `M4`,
`L1`) to give T230 and T231 a complete, uncluttered tablet experience. Defer
`M5` (radial quick menu) and `G3` (long-press selection) unless real-device
testing shows a gap, and reject `K2` (handwriting-to-TeX) because it breaks the
dependency and binary limits.

## Limits every idea is measured against

| Limit | Value | Context / Source |
|-------|-------|------------------|
| Target device | Lenovo Tab M11 (TB330FU): 11.0-inch, 1920×1200 px (16:10, ~207 ppi), Android 15 (ZUI 17), Mali-G52 (OpenGL ES 3.2), active stylus | [[T226 Tablet interaction proposal]]; at 1.33×–1.5× Android density scale the viewport is ~1440×900 dp to 1280×800 dp |
| Desktop UI preservation | Linux and Windows layouts, shortcuts and behaviour must not regress | [[T226 Tablet interaction proposal]]; desktop 32 px left strip ([[ADR-T126-1 Menus drawn as translucent rounded islands]]) stays unchanged |
| Shipped binary | Under 20 MiB (20 971 520 bytes); fast start-up; per-font guards stay | [[ADR-T82-1 Shipped binary limit of 20 MiB]] |
| Dependencies & safety | No new crate in a desktop build without an ADR; no `unsafe` outside the platform allow-list | [[ADR-0014 Minimal dependencies and no unsafe]] |
| File format promise | Saved `.draw` files stay backward-compatible and canonical across desktop and tablet | [[ADR-T108-1 The draw file format and its promise]] |
| Overlay-only re-render | Under 2 ms | [[ADR-T24-5 Redraw budgets]] |
| Full re-render | Under 16 ms (60 Hz) / ideally under 11 ms at 90 Hz; pan/zoom reuses cached document layer | [[ADR-T24-5 Redraw budgets]], [[ADR-T26-1 Reuse the document layer during pan and zoom]] |
| Headless hot paths | Hit-test, eraser scan, culling, stroke finish, RDP under 1 ms; snapped move under 4 ms | [[ADR-T14-1 Performance budgets]] |
| Idle CPU | ≈ 0 %: blocking event loop sleeps until an event arrives | [[ADR-T12-1 Blocking event loop with cached frame]] |
| Architecture reuse | Headless core, `Gpu`/`Platform` traits, OpenGL ES 3.0 backend, per-point pressure, `RawEvent` pen samples, device loss | [[ADR-0003 Headless core and thin shell]], [[ADR-T140-1 The Gpu and Platform traits]], [[ADR-T145-1 GL context, function table and Gpu over OpenGL ES 3.0]], [[ADR-T35-2 Pressure as per-point width factors on pen strokes]], [[ADR-T162-1 RawEvent carries the backend records and the pen samples]], [[ADR-T189-2 Device loss in the Gpu trait]] |

Today `src/shell/toolbar.rs` uses fixed `BUTTON_PX = 32.0` px (~3.9 mm at
207 ppi) and `FLY_BUTTON_PX = 24.0` px (~2.9 mm), stacked vertically into 22
toolbar buttons plus up to 6 page buttons (~1 020 px tall with islands). That
is roughly half of Material Design's 48 dp minimum touch target and overflows
shorter viewports (portrait or split-screen). All binary and frame-time figures
under *Ideas* are estimates to be verified on hardware in [[T230 Touch and pen input on Android]]
and [[T231 Touch interface]].

## Survey

> **Verification note:** Official documentation claims below were compiled
> offline without live web fetches and are tagged `(unverified live)` in the
> source table so fast-moving OEM details can be spot-checked on the Lenovo
> Tab M11.

**Survey matrix (13 apps × 10 interaction topics)**

The 13 surveyed apps are compared below across all 10 interaction topics in
two tables (topics 1–5 and topics 6–10), followed by Android/Material
guidelines and key takeaways.

**Topics 1–5: tools & colours, undo/redo, selection, erasing, pan & zoom**

| App | 1. Choosing tools & colours | 2. Undo & redo | 3. Selecting & moving | 4. Erasing (button, flip, tool) | 5. Pan & zoom |
|-----|-----------------------------|----------------|-----------------------|---------------------------------|---------------|
| **Nebo** | Top horizontal toolbar with pen/highlighter/eraser/lasso, quick colour swatches and thickness dots; collapsible chrome | Top-bar buttons + 2-finger tap undo, 3-finger tap redo | Lasso tool selects ink/math; tap selection for contextual floating bar (copy, delete, convert, colour) | Dedicated eraser tool (stroke/pixel), stylus barrel button erase (on supported pens), plus scratch-out gesture over ink | 1-finger pan (when stylus mode is on) and 2-finger pinch zoom on freeform/infinite boards; 2-finger scroll on structured pages |
| **GoodNotes** | Top two-tier bar (collapsible) with tool icons, 3 favourite colour slots and 3 stroke-width presets; tap active tool for popover | Top-bar buttons + 2-finger tap undo, 3-finger tap redo | Lasso tool (freeform/rectangular); tap inside lasso for contextual bar (cut, copy, delete, resize, colour, arrange) | Eraser tool (whole-stroke or precision, auto-deselect option), stylus double-tap/barrel button toggle, flipped eraser end | 2-finger pinch/pan in edit mode; 1-finger pan in read-only mode or when stylus-only drawing is active |
| **Notability** | Floating movable horizontal/vertical pill toolbar (dockable to any edge) with favourite tools, colour & width popover | Top/pill undo button (long-press for redo) + 2-finger tap undo, 3-finger tap redo | Lasso tool (freeform or box); tap selection for floating action bar (style, duplicate, copy, delete, convert) | Eraser tool (whole-stroke / partial), stylus button switch | 2-finger scroll/pinch zoom; 1-finger pan when stylus-only input or hand mode is active |
| **Samsung Notes** | Collapsible top or side toolbar + expandable favourite-pen drawer (saved pen+colour+width combos) | Toolbar undo/redo buttons + 2-finger tap undo / 3-finger tap redo on recent versions | Lasso / rectangle select tool; floating toolbar above selection (style, copy, cut, delete, align, lock) | Eraser tool (stroke/area), S Pen side button hold-to-erase, flipped eraser where supported | 1-finger scroll/pan in stylus-only mode; 2-finger pinch zoom; optional zoom lock |
| **OneNote** | Top ribbon / Draw tab with pen presets (each stores colour + thickness); tap active pen again to open colour/width popover | Top-left quick-access Undo/Redo buttons | Lasso Select tool; tap selection for floating menu (copy, cut, delete, ink-to-math) | Eraser tool (stroke/point), stylus barrel button and tail eraser via OS stylus APIs | 1-finger pan when "Draw with Touch" is off; 2-finger pinch zoom and pan on infinite canvas |
| **Squid** | Compact top bar with tool buttons and quick colour/width selector; minimal chrome | Top-bar undo/redo buttons | Select tool (lasso/box); floating contextual menu for move, scale, colour, copy, delete | Eraser tool (stroke/pixel), finger-as-eraser option ("Finger erases"), active stylus button & tail eraser | 2-finger pinch zoom and pan; 1-finger pan when finger action is set to Pan instead of Erase |
| **Xournal++ (touch mode)** | Collapsible top/side toolbars (customisable profiles) with pen/highlighter/shapes/eraser/select and colour palette | Toolbar buttons; gesture support varies by platform build | Select Region / Select Rectangle tools; drag handles to scale, right-click/context menu for actions | Dedicated eraser tool (standard/delete-stroke/whiteout), stylus barrel button 1/2 remappable, tail eraser | 2-finger pinch zoom and pan (touchscreen mode disables finger drawing so fingers only pan/zoom) |
| **Write (Stylus Labs)** | Minimal top bar (dockable/auto-hide) with pen slots (colour+width), tool toggles, and overflow menu | Top-bar undo/redo buttons + configurable gestures | Selection tool + bookmark/rule selection; contextual toolbar for cut/copy/paste/reflow/delete | Dedicated eraser tool, stylus barrel button hold-to-erase, optional finger-erase mode | 1-finger scroll/pan when stylus-only mode is enabled; 2-finger pinch zoom |
| **Concepts** | Signature rotatable radial tool wheel (dockable to corner/edge) holding tool slots with per-slot colour/width/opacity; Copic colour wheel popover | Status-bar buttons + 2-finger tap undo, 3-finger tap redo (user-configurable gestures) | Selection tool (Item Picker / Lasso) or configurable 1-finger/stylus-button tap-and-hold; bottom contextual bar (duplicate, lock, scale, rotate, delete, group) | Slice/Hard/Soft Mask eraser tools; configurable stylus button action (erase, select, undo, pan) | 1-finger pan when Finger Action = Pan (stylus-only draw); 2-finger pinch zoom & rotate on infinite canvas |
| **Excalidraw (touch)** | Compact top pill for tools; colour/stroke/fill/opacity drawer collapses to a toggleable left/bottom sheet on narrow viewports | Bottom-left undo/redo pill | Tap shape to select; drag resize/rotate handles; contextual bar / properties drawer for duplicate, delete, z-order, lock | Eraser tool (whole-stroke drag); no dedicated stylus barrel mapping in browser beyond pointer type | 2-finger pinch zoom & pan; Hand tool for 1-finger pan; zoom percentage pill resets to 100% |
| **tldraw (touch)** | Compact bottom floating tool dock (overflow popover for secondary tools) + top-right collapsible style panel (colour, size, dash, fill) | Top-left undo/redo buttons | Tap or drag marquee to select; 8 resize handles + contextual quick-actions menu (duplicate, delete, arrange, lock) | Eraser tool (drag across shapes); stylus pointer events supported via Pointer Events API | 2-finger pinch zoom & pan; Hand tool for 1-finger pan; zoom menu (`Zoom to fit`, `Reset 100%`) |
| **Krita** | Full desktop dockers collapse in tablet/canvas-only mode; on-canvas **Pop-up Palette** (radial brush presets + colour ring + recent colours) on right-click/stylus button | 2-finger tap undo, 3-finger tap redo (configurable touch gestures) | Selection tools + Transform tool with handles | Eraser mode toggle (`E` / toolbar button) turning any brush into an eraser; stylus tail eraser & mappable barrel buttons | 2-finger pinch zoom, rotate and pan; 1-finger pan when touch painting is disabled |
| **Infinite Painter** | Minimal edge-tucked floating tool/brush/colour/size sliders (drag-to-scrub size & opacity); full canvas by default | Bottom/corner undo-redo + 2-finger tap undo, 3-finger tap redo | Lasso/box selection with floating bottom action strip (copy, paste, transform, fill, clear) | Dedicated eraser tool sharing brush library; stylus barrel button mappable (eraser, eyedropper, undo, quick menu) | 2-finger pinch zoom, rotate and pan; 1-finger pan when stylus-only mode is on |

**Topics 6–10: palm rejection, screen edges, pages & backgrounds, PDF annotation, keyboard shortcuts on touch**

| App | 6. Palm rejection | 7. Writing near the screen edge | 8. Pages & backgrounds | 9. PDF annotation | 10. Where keyboard shortcuts go on touch |
|-----|-------------------|---------------------------------|------------------------|-------------------|------------------------------------------|
| **Nebo** | Stylus-only ink mode + OS palm rejection; ignores finger ink while pen is active | Edge padding / overscroll on freeform boards; collapsible top bar keeps corners free | Structured reflowing pages, Document pages, and Infinite Boards; blank/lined/grid/dot patterns | Import PDF as background pages; annotate with ink/highlighter, export flattened PDF | Gestures replace shortcuts (2/3-finger tap, scratch-out, hold-to-straighten); overflow `⋯` menu holds export/page commands |
| **GoodNotes** | Hardware + software palm rejection with configurable writing posture (left/right hand angles) | Toolbar collapses or stays at top away from bottom palm rest; generous page overscroll beyond page margin | Multi-page notebooks with thumbnail drawer; templates (blank, dotted, grid, Cornell, dark/light paper) | First-class PDF import (page-per-PDF-page background), outline/thumbnails, text highlight & ink | Floating contextual bars, tool popovers, 2/3-finger tap, hold-at-end shape snap, and `⋯` document menu |
| **Notability** | Hardware + built-in Palm Rest / stylus-only mode | Movable dock lets writer keep buttons away from dominant-hand edge; canvas overscroll | Continuous vertical scroll or single-page flip; paper templates & colours | Import PDF as editable note pages, reorder/insert blank pages between PDF pages | Movable dock + selection popovers + `⋯` menu + gestures; hardware keyboard shortcuts still work when attached |
| **Samsung Notes** | Stylus-only ("Finger drawing off") + One UI / S Pen proximity lock | Scrollable page margins and edge-panel exclusion while S Pen hovers; auto-hide toolbar | Vertical scrolling or horizontal pages; page sorter drawer; templates & dark-mode inversion | Import PDF into note pages, annotate with S Pen, add blank pages, export annotated PDF | Favourite-pen tray, floating selection bar, toolbar popovers, and `⋯` overflow menu |
| **OneNote** | Stylus-only ("Draw with Touch" off) + Android `TOOL_TYPE_STYLUS` filtering | Infinite canvas naturally pans past screen edges so user pulls writing area to centre | Section/page tree drawer; rule lines, grid lines, page colour | "Printout" inserts PDF pages as locked background images on the infinite canvas | Ribbon tabs + contextual selection popup + `⋯` menu |
| **Squid** | "Active stylus" hardware palm rejection (finger never draws ink) | Infinite or paged canvas with overscroll margins; minimal top chrome | Multi-page notes with page switcher; lined/grid/dot/music/engineering paper backgrounds | Paid PDF import plugin renders PDF pages as locked backgrounds, annotate & export PDF | Compact top bar + overflow `⋯` menu; finger-as-eraser option replaces eraser shortcut |
| **Xournal++ (touch mode)** | "Touchscreen" mode restricts drawing to stylus (`TOOL_TYPE_STYLUS`) and routes finger to pan/zoom | Scrollbars/margins let page edges scroll inward; dockable/hideable toolbars | Multi-page document with page sidebar; ruled, graph, dotted, plain, or image backgrounds | Core strength: opens PDF as locked background layer (linked or embedded), ink/LaTeX overlay, PDF export | Floating/dockable toolbars, menu bar / overflow menus, remappable stylus buttons; keeps full desktop shortcuts when keyboard present |
| **Write (Stylus Labs)** | Stylus-only ink + finger pan/erase separation | Continuous scrolling sheet with overscroll so edges pull to centre; minimal hideable top bar | Continuous or paged SVG documents; ruled/grid/dot backgrounds; bookmarks | Limited (SVG-native; PDF via conversion rather than direct background) | Minimal top bar + overflow menu + stylus button; intentionally tiny command set |
| **Concepts** | Stylus-only drawing (Finger Action = Pan / Do Nothing / Select); proximity lock | Edge-dockable wheel can move to opposite corner; infinite canvas eliminates fixed edge traps | Infinite canvas or bounded artboard; dot/square/isometric/lined grids & dark/light paper | Import PDF pages onto infinite canvas (drag pages out as locked/layered images) | Customisable radial wheel + status-bar pills + configurable 2/3/4-finger tap gestures |
| **Excalidraw (touch)** | Relies on browser Pointer Events (`pointerType`); limited palm rejection compared to native apps | Infinite canvas pans freely; bottom/top pills stay compact | Single infinite canvas (no native pages); optional snap grid | No native PDF annotation (image paste only) | Touch-friendly Command Palette button (`/` or menu) + hamburger menu + contextual style drawer |
| **tldraw (touch)** | Browser Pointer Events; basic palm rejection via OS | Infinite canvas pans freely; minimal bottom dock with hide-UI toggle | Multi-page dropdown menu; optional dot grid | Image/PDF drop as canvas assets (not native page-per-PDF-page) | Top-left menu + Action bar + touch-accessible `Actions` popover replacing desktop shortcuts |
| **Krita** | Touch-painting toggle off + proximity lock while stylus hovers | Canvas-only mode (`Tab` / 4-finger tap) hides all dockers; canvas overscroll pans edges to centre | Multi-layer documents (not multi-page notebooks); reference images & grids | Not a PDF annotator | Radial Pop-up Palette + configurable multi-finger tap gestures (2/3/4-finger) + toolbar dockers |
| **Infinite Painter** | Stylus-only painting + Android palm rejection | Edge-tucked collapsible controls; infinite canvas overscroll and canvas rotation | Layer stack + reference image; perspective/grid guides | Not a PDF annotator | Swipe/pinch/tap gestures + customizable floating Quick Menu + compact edge sliders |

**Platform and design guidelines**

- **Android stylus and motion input (`MotionEvent` / NDK `AMotionEvent`):**
  Android distinguishes pointers via `getToolType()` (`TOOL_TYPE_STYLUS`,
  `TOOL_TYPE_ERASER`, `TOOL_TYPE_FINGER`, `TOOL_TYPE_PALM`), reports stylus
  barrel buttons in `getButtonState()` (`BUTTON_STYLUS_PRIMARY`,
  `BUTTON_STYLUS_SECONDARY`), delivers hover coordinates before tip contact via
  `ACTION_HOVER_MOVE`, and batches high-frequency digitiser reports into
  historical samples (`getHistorySize()`, `getHistoricalX()`,
  `getHistoricalPressure()`, `getHistoricalAxisValue(AXIS_TILT)`). Since
  Android 13, hardware palm rejection marks rejected pointers with
  `FLAG_CANCELED` on `ACTION_POINTER_UP` / `ACTION_CANCEL` so apps can roll
  back any stray touch that began just before the OS classified it as a palm.
  (`https://developer.android.com/develop/ui/views/touch-and-input/stylus-input/stylus-input-in-your-app`,
  `https://developer.android.com/develop/ui/views/touch-and-input/stylus-input/advanced-stylus-features`,
  `https://developer.android.com/reference/android/view/MotionEvent` — all
  unverified live.)
- **Android edge-to-edge & gesture navigation (`WindowInsets` & exclusion rects):**
  Android 15 enforces edge-to-edge layouts by default. Apps must pad floating
  UI away from `WindowInsets` (status bar, gesture pill, camera cutout) and may
  call `View.setSystemGestureExclusionRects()` (capped by Android at 200 dp per
  vertical edge) to prevent edge ink strokes from triggering the system Back
  swipe. (`https://developer.android.com/develop/ui/views/layout/edge-to-edge`,
  `https://developer.android.com/develop/ui/views/touch-and-input/gestures/gesturenav`
  — unverified live.)
- **Material Design 3 touch targets and adaptive window size classes:**
  Interactive touch targets must be at least **48 × 48 dp** (~64–72 physical px
  on the Lenovo Tab M11 at 1.33×–1.5× scale) with at least **8 dp** separation
  between adjacent targets, even when the visible icon is smaller (24–40 dp).
  Adaptive layouts switch cleanly across **Expanded** (≥ 840 dp — tablet
  landscape), **Medium** (600–839 dp — tablet portrait), and **Compact**
  (< 600 dp — split-screen half-width).
  (`https://m3.material.io/foundations/accessible-design/accessibility-basics`,
  `https://m3.material.io/foundations/layout/applying-layout/window-size-classes`
  — unverified live.)

**Key patterns distilled for draw**

1. **Universal stylus/finger split (Nebo, GoodNotes, OneNote, Squid, Xournal++, Write, Concepts, Samsung Notes):**
   With a stylus present, the pen drives the active drawing/editing tool and
   fingers navigate (1-finger pan, 2-finger pinch zoom) and trigger quick
   gestures (2-finger tap undo, 3-finger tap redo). Trying to draw with a finger
   by default ruins palm rejection.
2. **Hold-at-end shape snap replaces `Z` (GoodNotes, Notability, Nebo, Samsung Notes):**
   `draw` already has `Command::RecognizeShape` ([[ADR-T109-1 Shape recognition on Z]],
   [[ADR-T117-1 Scored shape recognition with looser limits]]); triggering it by
   holding the pen tip still for ~350 ms at the end of a stroke needs no new
   algorithm and removes the #1 missing shortcut during diagram sketching.
3. **One compact floating island + popovers beats a 28-button strip (Notability, GoodNotes, tldraw, Excalidraw):**
   Grouping tools with popovers for colour/width/shapes, showing a contextual
   bar only when shapes are selected, and exposing the rest via a touch-sized
   command palette keeps > 90 % of the 1920×1200 screen clear while keeping
   every button ≥ 48 dp.
4. **PDF annotation fits `draw`'s existing page + background plan:**
   All top math/study apps (GoodNotes, Nebo, Notability, Samsung Notes,
   Xournal++) treat PDF pages as locked background layers beneath vector ink —
   which matches [[T228 Background image layer]] and [[T233 PDF pages as backgrounds]]
   directly, needing only a touch-friendly page/background switcher (`M4`).

**Survey sources**

All URLs below are official documentation pages cited offline (`unverified
live` — not fetched at the time of writing):

| Source | Official documentation URL | Status |
|--------|----------------------------|--------|
| Nebo | `https://app-support.myscript.com/en/support/home` | unverified live |
| GoodNotes | `https://support.goodnotes.com/hc/en-us` | unverified live |
| Notability | `https://support.gingerlabs.com/hc/en-us` | unverified live |
| Samsung Notes | `https://www.samsung.com/us/support/owners/app/samsung-notes` | unverified live |
| OneNote | `https://support.microsoft.com/en-us/onenote` | unverified live |
| Squid | `https://www.squidnotes.com/help/` | unverified live |
| Xournal++ | `https://xournalpp.github.io/guide/manual/` | unverified live |
| Write (Stylus Labs) | `https://www.styluslabs.com/write/userguide.html` | unverified live |
| Concepts | `https://concepts.app/en/android/manual/` | unverified live |
| Excalidraw | `https://docs.excalidraw.com/` | unverified live |
| tldraw | `https://tldraw.dev/docs/introduction` | unverified live |
| Krita | `https://docs.krita.org/en/user_manual/getting_started/navigation.html` | unverified live |
| Infinite Painter | `https://www.infinitestudio.art/painter.php` | unverified live |
| Android Stylus & MotionEvent | `https://developer.android.com/develop/ui/views/touch-and-input/stylus-input/stylus-input-in-your-app` | unverified live |
| Android Edge-to-Edge & Gestures | `https://developer.android.com/develop/ui/views/touch-and-input/gestures/gesturenav` | unverified live |
| Material Design 3 Targets & Layout | `https://m3.material.io/foundations/accessible-design/accessibility-basics` | unverified live |

## Command inventory

Every variant of `enum Command` in `crates/draw-core/src/core/command.rs`
(44 variants), every binding in `crates/draw-core/src/core/keymap.rs`, the
modal overlays in `crates/draw-core/src/core/command_palette.rs` and
`crates/draw-core/src/core/sheet.rs`, the desktop toolbar in
`src/shell/toolbar.rs`, and the shell-intercepted chords in `src/shell/app.rs`
are classified below as:

- **`needs touch path`** — must be reachable without a keyboard in [[T230 Touch and pen input on Android]] / [[T231 Touch interface]], with covering idea ID(s).
- **`keyboard-only`** — remains active when a hardware keyboard is connected, but does not warrant dedicated touch chrome (many are still reachable via `M3` automatically because `CommandPalette` reads `BINDINGS`).
- **`not applicable on tablet`** — desktop-specific diagnostic or clipboard-image mechanism that does not apply directly on Android.

**Part A — Every variant of `enum Command` (44 variants)**

| Command variant | Current shortcut / toolbar (`keymap.rs`, `toolbar.rs`) | Disposition | Rationale | Idea ID(s) |
|-----------------|--------------------------------------------------------|-------------|-----------|------------|
| `SetTool(Tool)` (`Pen`, `Line`, `Arrow`, `Rect`, `Ellipse`, `Grid`, `Text`, `Eraser`, `Bucket`, `Select`, `Hand`) | `D W A R C G T E B V H`; 11 toolbar buttons (32 px) | `needs touch path` | Core drawing and editing tools; high-frequency tools sit on the primary dock, geometric shapes group cleanly in portrait/split-screen; `Hand` is optional when finger always pans | `M1`, `L1`, `P1`, `T1` |
| `SetColor(ColorId)` (colours `1`–`6`) | `1`–`6`; 6 swatch buttons in toolbar | `needs touch path` | Constant use for highlighting steps in math derivations; 3–6 quick swatches + colour popover on dock and selection bar | `M1`, `M2`, `T1` |
| `WidthUp` | `]`; no toolbar button | `needs touch path` | No touch path today; essential for headings vs dense subscripts; covered by width stepper/presets in pen popover | `M1`, `T1` |
| `WidthDown` | `[`; no toolbar button | `needs touch path` | Same as `WidthUp`; paired in the stroke width popover | `M1`, `T1` |
| `CycleSmoothing` | `S`; no toolbar button | `needs touch path` | Useful to tune anti-tremor for stylus feel on glass; belongs in pen popover and command palette | `M1`, `M3` |
| `Undo` | `Ctrl+Z`; toolbar arrow | `needs touch path` | Highest-frequency action while writing maths; 2-finger tap plus dock button | `G2`, `M1`, `T1` |
| `Redo` | `Ctrl+Shift+Z`, `Ctrl+Y`; toolbar arrow | `needs touch path` | Paired with Undo; 3-finger tap plus dock button | `G2`, `M1`, `T1` |
| `Copy` | `Ctrl+C`; no toolbar button | `needs touch path` | Reuse sub-expressions or diagrams across steps; contextual selection bar | `M2`, `M3` |
| `Cut` | `Ctrl+X`; no toolbar button | `needs touch path` | Move expressions across pages or canvas regions; contextual selection bar | `M2`, `M3` |
| `Paste` | `Ctrl+V`; no toolbar button | `needs touch path` | Paste copied shapes or text at canvas tap / cursor; selection/canvas menu & IME bar | `M2`, `M3`, `K1` |
| `Duplicate` | `Ctrl+D`, `Alt+drag`; no toolbar button | `needs touch path` | Faster than copy+paste for repeating diagram nodes or equations; 1-tap button on selection bar | `M2`, `M3` |
| `SelectAll` | `Ctrl+A`; no toolbar button | `needs touch path` | Useful for shifting a whole page of notes; reachable in touch command palette & selection overflow | `M3`, `M2` |
| `GridFromText` | `Ctrl+T`; no toolbar button | `keyboard-only` | Competitive-programming shortcut for turning pasted sample tables into grids; rarely used without a keyboard (still listed in `M3` if needed) | — |
| `GraphFromText` | `Ctrl+L`; no toolbar button | `keyboard-only` | Competitive-programming edge-list generator; assumes keyboard/clipboard input (still listed in `M3`) | — |
| `PlotFromText` | `Ctrl+P`; no toolbar button | `keyboard-only` | Competitive-programming coordinate-list plotter; assumes keyboard input (still listed in `M3`) | — |
| `ScaleUp` | `Alt+]`; no toolbar button | `keyboard-only` | Discrete 10 % keyboard nudge; superseded on tablet by direct drag on enlarged corner resize handles (`T1`) | — |
| `ScaleDown` | `Alt+[`; no toolbar button | `keyboard-only` | Discrete 10 % keyboard nudge; superseded on tablet by direct corner-handle drag (`T1`) | — |
| `RaiseSelection` | `Ctrl+]`; no toolbar button | `needs touch path` | Occasional diagram layering fix; selection overflow menu and touch command palette | `M2`, `M3` |
| `LowerSelection` | `Ctrl+[`; no toolbar button | `needs touch path` | Same as `RaiseSelection` | `M2`, `M3` |
| `SelectionToTop` | `Ctrl+Shift+]`; no toolbar button | `needs touch path` | Same as `RaiseSelection` | `M2`, `M3` |
| `SelectionToBottom` | `Ctrl+Shift+[`; no toolbar button | `needs touch path` | Same as `RaiseSelection` | `M2`, `M3` |
| `Align(Side)` (`Left`, `Right`, `Top`, `Bottom`) | `Alt+Left/Right/Up/Down`; no toolbar button | `needs touch path` | Helpful when tidying multi-box diagrams; selection overflow menu (`⋯`) and touch command palette | `M2`, `M3` |
| `Distribute(Axis)` (`Horizontal`, `Vertical`) | `Alt+H`, `Alt+V`; no toolbar button | `needs touch path` | Same as `Align(Side)`; selection overflow menu and touch command palette | `M2`, `M3` |
| `RecognizeShape` | `Z`; no toolbar button | `needs touch path` | Turning rough lines/circles/boxes into crisp shapes is huge on a tablet; hold-at-end gesture plus optional palette action | `G4`, `M3` |
| `DeleteSelection` | `Delete`, `Backspace`; no toolbar button | `needs touch path` | Core selection action; prominent trash button on contextual selection bar | `M2`, `T1` |
| `ClearAll` | `Ctrl+Backspace`; no toolbar button | `needs touch path` | Clear a scratch page quickly (undoable); placed behind `⋯` document/command palette so it is never tapped by accident | `M3` |
| `LockSelection` | `Ctrl+K`; no toolbar button | `needs touch path` | Prevent accidental moving/erasing of reference diagrams or frames; selection bar toggle | `M2`, `M3` |
| `UnlockAll` | `Ctrl+Shift+K`; no toolbar button | `needs touch path` | Recover locked shapes without a keyboard; document menu / touch command palette | `M3` |
| `Cancel` | `Esc`; no toolbar button | `needs touch path` | Clear selection by tapping empty canvas; dismiss popovers/palette by tapping outside or Android Back gesture | `M1`, `M2`, `M3` |
| `ResetView` | `0`; no toolbar button | `needs touch path` | Return to 100 % zoom at origin after deep zooming into a proof; zoom badge tap & command palette | `G1`, `M1`, `M3` |
| `FitView` | `F`; no toolbar button | `needs touch path` | Frame the whole note sheet in one tap; zoom badge popover & command palette | `G1`, `M1`, `M3` |
| `GoToPage(usize)` (pages 1–6) | `Alt+1`…`Alt+6`; 6 bottom strip buttons (clipped on short windows) | `needs touch path` | Multi-page math notebooks and PDF pages need an always-reachable page pill and page drawer | `M4`, `M1`, `T1` |
| `ToggleToolbar` | `Tab`; no toolbar button | `needs touch path` | Full-screen distraction-free writing, especially in portrait/split-screen; collapse-to-pill button on the dock | `M1`, `L1` |
| `ExportView` | `Ctrl+E`; no toolbar button | `needs touch path` | Export/share a PNG of a worked solution from the tablet; document menu / touch command palette | `M3` |
| `SaveFile` | `Ctrl+S`; no toolbar button | `needs touch path` | Save `.draw` notes explicitly (alongside autosave); document menu / touch command palette | `M3` |
| `ExportSvg` | `Ctrl+Shift+E`; no toolbar button | `needs touch path` | Export crisp vector notes for study sheets; document menu / touch command palette | `M3` |
| `CopyImage` | `Ctrl+Shift+C`; no toolbar button | `not applicable on tablet` | Desktop X11/Wayland/Win32 selection-PNG clipboard flow; Android sharing uses PNG/SVG export (`ExportView` / `ExportSvg`) instead | — |
| `ToggleSmartSnap` | `X`; toolbar `X` toggle | `needs touch path` | Helpful when sketching geometric diagrams; tool options popover & command palette | `M1`, `M3` |
| `ToggleGridSnap` | `Shift+G`; toolbar `#` toggle | `needs touch path` | Aligns axes, tables and plots; tool options popover & command palette | `M1`, `M3` |
| `ToggleNumbering` | `N`; toolbar `N` toggle | `needs touch path` | Auto-numbering graph nodes/boxes; shapes/tool options popover & command palette | `M1`, `M3` |
| `ResetNumbering` | `Shift+N`; no toolbar button | `keyboard-only` | Contest-specific counter reset; low frequency on tablet (still accessible via `M3` palette) | — |
| `ToggleZeroBased` | `Ctrl+N`; no toolbar button | `keyboard-only` | Contest-specific 0- vs 1-indexed node numbering toggle (still accessible via `M3` palette) | — |
| `GridCols(i32)` | `ArrowLeft` / `ArrowRight`; 24 px flyout `-`/`+` | `needs touch path` | Desktop 24 px flyout is unusable by finger; enlarge to 48 dp stepper in the Grid tool popover | `M1`, `T1` |
| `GridRows(i32)` | `ArrowUp` / `ArrowDown`; 24 px flyout `-`/`+` | `needs touch path` | Same as `GridCols(i32)`; paired in the Grid tool popover | `M1`, `T1` |

**Part B — Non-`Command` interaction entry points (`editor.rs`, `command_palette.rs`, `sheet.rs`, `toolbar.rs`, `app.rs`)**

| Entry point & source | Current input | Disposition | Rationale | Idea ID(s) |
|----------------------|---------------|-------------|-----------|------------|
| Command palette (`editor.rs`, `command_palette.rs`, [[ADR-T111-1 Command palette as a modal editor state]]) | `Ctrl+Shift+P`, typing, `↑`/`↓`, `Enter`, `Esc` | `needs touch path` | Gives every command in `BINDINGS` a clean touch path without bloating the dock; needs a dock button, 48 dp tappable rows, category chips and finger scroll | `M3`, `T1` |
| Shortcut sheet (`editor.rs`, `sheet.rs`, [[ADR-T113-1 Shortcut sheet as a second modal overlay]]) | `?`, `←`/`→`, `1`–`9`, `Esc` | `keyboard-only` | A cheat sheet of desktop key chords is only relevant when a hardware keyboard is attached | — |
| Zoom at cursor (`sheet.rs` `EXTRA_ROWS`, `editor.rs`) | Mouse `Wheel` | `needs touch path` | Core infinite-canvas navigation; 2-finger pinch zoom around midpoint | `G1` |
| Pan from any tool (`sheet.rs` `EXTRA_ROWS`, `editor.rs`) | `Middle drag`, `Space + drag` | `needs touch path` | Core navigation while writing; 1-finger drag (in stylus-only mode) or 2-finger drag | `P1`, `G1` |
| Minimap (`editor.rs`, [[ADR-T110-1 Minimap geometry, routing and overview cache]]) | Shown while `Space` held or middle-dragging; click/drag jumps view | `needs touch path` | Useful on large infinite math boards; toggleable from the zoom pill (`M1` / `G1`) rather than `Space` | `M1`, `G1` |
| Temporary eraser from any tool (`sheet.rs` `EXTRA_ROWS`, `editor.rs`) | `Right drag` (or tablet barrel button) | `needs touch path` | Essential for fast corrections in math proofs; stylus barrel button (`BUTTON_STYLUS_PRIMARY`) and flipped tail eraser (`TOOL_TYPE_ERASER`) | `P2` |
| Fading laser pointer (`app.rs` `LaserLayer`, [[ADR-T106-2 Laser key, fade and look]]) | Hold `Q` while moving pointer | `keyboard-only` | Live screen-sharing presenter pointer; not needed for solo handwritten math on a tablet | — |
| Constrain while drawing (`sheet.rs` `EXTRA_ROWS`) | Hold `Shift` (square/circle, 45° lines/arrows) | `needs touch path` | Replaced on tablet by smart snap + hold-at-end recognition (`G4`) and optional constrain toggle in Shapes popover | `G4`, `M1` |
| Suppress snapping while drawing (`sheet.rs` `EXTRA_ROWS`) | Hold `Alt` | `keyboard-only` | Rare modifier; toggle smart/grid snap off in tool options instead | — |
| Duplicate while moving (`sheet.rs` `EXTRA_ROWS`) | `Alt + drag` selection | `needs touch path` | Replaced by 1-tap `Duplicate` on the floating selection bar | `M2` |
| Resize selection via corner handles (`sheet.rs` `EXTRA_ROWS`, [[ADR-T91-1 Resize handles and scale rules]]) | Drag corner handle (`Shift` locks aspect) | `needs touch path` | Works directly with pen or finger once handle hit targets are scaled to ≥ 48 dp (`T1`) | `T1`, `M2` |
| Text & TeX block editing (`sheet.rs` `EXTRA_ROWS`, `editor.rs`, [[ADR-T29-2 Text edit mode]]) | Type chars, `Enter`, `Backspace`, `Esc`/`Ctrl+Enter` finish, `Ctrl+Z` cancel, `Ctrl+]`/`[` size, `Ctrl+V` paste | `needs touch path` | Needs Android IME open/close, viewport pan above keyboard, and a quick TeX accessory bar (`$`, `\`, `{ }`, `^`, `_`, `\frac`, size, Done/Cancel) | `K1`, `T1` |
| Edit text inside shape or grid cell (`sheet.rs` `EXTRA_ROWS`) | `T`, click in shape; `Tab`/`Enter` cell step | `needs touch path` | Tap inside shape/cell with Text tool (or double-tap) opens IME (`K1`); `Tab`/`Shift+Tab` cell-stepping remains `keyboard-only` | `K1` |
| Diagnostics dump (`app.rs` `DUMP_CHORD`, [[ADR-T47-1 Flight recorder and capped session log]]) | `Ctrl+Shift+L` | `not applicable on tablet` | Developer log dump; retrieved via ADB / debug options rather than a canvas touch button | — |
| Diagnostics mark (`app.rs` `MARK_CHORD`, [[ADR-T200-1 Frame context, marks and segments]]) | `Ctrl+Shift+M` | `not applicable on tablet` | Developer profiling mark; still works if a hardware keyboard is connected | — |
| Editor snapshot (`app.rs` `SNAPSHOT_CHORD`, [[ADR-T74-1 Line-based editor snapshot format]]) | `Ctrl+Shift+S` | `not applicable on tablet` | Regression-test capture for developers; still works with a hardware keyboard | — |

## How the ideas are scored

- **Value** 1–5 for a person writing mathematics and annotating problems with a
  stylus on an 11-inch Android tablet.
- **Cost** = size (`S` = 1, `M` = 2, `L` = 4) + risk to `draw`'s *minimal,
  fast, desktop-unregressed* goal (`low` = 0, `medium` = 1, `high` = 2).
- **Score** = value ÷ cost.

Value and risk are judgement calls; treat small score differences as ties.

## Ranking

The owner fills *Verdict* with `accepted`, `later` or `rejected`.

| # | Idea | Value | Size | Risk | Cost | Score | Verdict |
|---|------|-------|------|------|------|-------|---------|
| 1 | P1 Pen draws, finger pans and zooms | 5 | S | low | 1 | 5.00 | accepted |
| 2 | P2 Stylus barrel button and flipped eraser end | 5 | S | low | 1 | 5.00 | accepted |
| 3 | G1 Two-finger pinch zoom and pan | 5 | S | low | 1 | 5.00 | accepted |
| 4 | G2 Two-finger tap undo and three-finger tap redo | 5 | S | low | 1 | 5.00 | accepted |
| 5 | P4 Pen hover cursor and historical high-rate samples | 4 | S | low | 1 | 4.00 | accepted |
| 6 | G4 Hold-at-end stroke shape recognition | 4 | S | low | 1 | 4.00 | accepted |
| 7 | T2 Screen-edge safe zones and system gesture exclusion | 4 | S | low | 1 | 4.00 | accepted |
| 8 | L1 Adaptive portrait and split-screen toolbar reflow | 4 | S | low | 1 | 4.00 | accepted |
| 9 | L2 Movable dock edge and left/right-handed mirror | 3 | S | low | 1 | 3.00 | accepted |
| 10 | P3 Hardware and software palm rejection | 5 | M | low | 2 | 2.50 | accepted |
| 11 | T1 Density-scaled 48 dp touch targets and enlarged handles | 5 | M | low | 2 | 2.50 | accepted |
| 12 | M1 Compact floating dock toolbar with colour and width popover | 5 | M | low | 2 | 2.50 | accepted |
| 13 | M2 Floating contextual selection bar | 4 | M | low | 2 | 2.00 | accepted |
| 14 | M3 Touch-friendly command palette and document menu | 4 | M | low | 2 | 2.00 | accepted |
| 15 | M4 Page switcher and background layer drawer | 4 | M | low | 2 | 2.00 | accepted |
| 16 | K1 On-screen keyboard integration and TeX formula accessory bar | 4 | M | medium | 3 | 1.33 | later |
| 17 | G3 Long press for quick selection and context actions | 3 | M | medium | 3 | 1.00 | later |
| 18 | M5 Optional radial quick menu | 2 | M | medium | 3 | 0.67 | later |
| 19 | K2 Handwriting-to-TeX conversion button | 2 | L | high | 6 | 0.33 | rejected |

## Recommended short list

| Build order | Idea | Size | Why |
|-------------|------|------|-----|
| 1 | P1 Pen draws, finger pans and zooms | S | Foundational input contract: separates stylus ink from finger navigation so every gesture and writing session feels natural. |
| 2 | P3 Hardware and software palm rejection | M | Essential beside P1: resting a wrist on the Lenovo Tab M11 while writing equations must never pan the sheet or trigger taps. |
| 3 | G1 Two-finger pinch zoom and pan | S | Replaces the mouse wheel and `Space` pan on the infinite canvas while reusing the cached document layer (`ADR-T26-1`). |
| 4 | G2 Two-finger tap undo and three-finger tap redo | S | Fastest correction loop on every tablet note app; keeps the pen on the paper instead of reaching for a toolbar corner. |
| 5 | M1 Compact floating dock toolbar with colour and width popover | M | Replaces the unclickable 32 px desktop strip on Android with a compact, collapsible dock for tools, colours, stroke width, undo/redo and pages. |

These five form the smallest usable tablet writing core (four input/gesture
ideas — `P1`, `P3`, `G1`, `G2` — in [[T230 Touch and pen input on Android]],
and `M1` in [[T231 Touch interface]]). To reach full daily-driver parity with
Nebo and GoodNotes across both tasks, accept the low-risk companions alongside
them: `P2`, `P4`, `G4` in T230, and `T1`, `T2`, `M2`, `M3`, `M4`, `L1` (plus
`K1` if typing TeX on the tablet matters to you) in T231.

## Decisions for the owner

1. **Default finger behaviour when a stylus is active (`P1`):** should one
   finger always pan the canvas (like Nebo, GoodNotes, OneNote, Concepts) or
   act as an eraser (Squid's optional mode)? Recommendation: **one finger pans**
   by default, with a one-tap "Finger draws" fallback toggle in `⋯` when the
   stylus is away.
2. **Stylus barrel button mapping (`P2`):** should holding the stylus side
   button temporarily erase (matching desktop right-drag and Nebo/Samsung
   Notes) or lasso-select? Recommendation: **temporary eraser** by default,
   matching desktop `draw` muscle memory. (Also confirm on the Lenovo Tab M11
   whether the bundled pen's side button emits `BUTTON_STYLUS_PRIMARY` or is
   intercepted by ZUI 17.)
3. **Toolbar default edge (`M1`, `L2`):** top horizontal island (like Nebo and
   GoodNotes, keeps the bottom palm area clear in landscape) or left/right
   vertical island (like desktop `draw`)? Recommendation: **top horizontal
   island by default**, with `L2` allowing left/right docking for users who
   prefer it. Open [tablet-prototype.html](tablet-prototype.html) to compare
   the layouts visually.
4. **On-screen TeX entry (`K1`) priority:** do you want typed `$…$` TeX
   formulas on the tablet right away in T231, or is handwritten ink enough for
   the first Android milestone (deferring `K1` to a follow-up task)?
   Recommendation: **accept `K1` as `later` or phase 2 of T231** unless you
   often type formulas on the tablet — Android IME + JNI insets carry the
   highest platform risk in T231.
5. **Confirm rejecting `K2` (handwriting-to-TeX):** Nebo's marquee feature is
   live math recognition, which requires a large ML model that violates
   [[ADR-0014 Minimal dependencies and no unsafe]] and
   [[ADR-T82-1 Shipped binary limit of 20 MiB]]. Recommendation: **reject `K2`**
   (consistent with `I3` in [[Feature proposal]]).

**Recorded verdicts (2026-12-20)**

- **Accepted for [[T230 Touch and pen input on Android]]:** `P1`, `P2`, `P3`, `P4`, `G1`, `G2`, `G4`.
- **Accepted for [[T231 Touch interface]]:** `T1`, `T2`, `M1`, `M2`, `M3`, `M4`, `L1`, `L2`.
- **Deferred (`later`):** `K1` (on-screen keyboard & TeX accessory bar, follow-up task after T231), `G3` (long-press context), `M5` (optional radial quick menu).
- **Rejected (`rejected`):** `K2` (handwriting-to-TeX — may be revisited in the distant future, rejected for now per `ADR-0014` and `ADR-T82-1`).
- **Decisions:** 1-finger pan by default with a "Finger draws" toggle in `⋯`; stylus barrel button acts as a temporary eraser; top horizontal dock default with `L2` allowing left/right docking.

## Ideas

## Pen and finger roles

### P1 Pen draws, finger pans and zooms

- **Value** — 5. Without separating stylus ink from finger navigation, resting a hand or nudging the sheet leaves stray marks everywhere.
- **Problem** — `draw` currently treats every pointer press identically (`PointerButton::Left`), so touch input draws unintended lines when the user tries to pan or rest a finger.
- **In use** — `TOOL_TYPE_STYLUS` drives the active tool (Pen, Shapes, Eraser, Select, Bucket, Text). `TOOL_TYPE_FINGER` pans the canvas with a 1-finger drag, pinches to zoom with 2 fingers, and still taps toolbar/menu buttons normally. A "Draw with finger" toggle in the `⋯` menu restores finger drawing when no stylus is at hand.
- **Size** — S. Filter `AMotionEvent` tool type in Android input translation (`crates/draw-sys/src/android/input*`) and route finger drags to pan when stylus-only mode is on.
- **Cost** — Start-up: none; frame time: negligible (one enum check per event); binary: ~1 KiB.
- **Risk** — low. Desktop platforms never emit finger tool types unless a touchscreen is used, so Linux and Windows mouse/pen-tablet paths are untouched.
- **Extends** — [[Pen tablets#Limits]] (desktop backends cannot distinguish touch from pen).
- **Dependency** — None; uses Android NDK `AMotionEvent_getToolType`.
- **Budgets** — None at risk.

### P2 Stylus barrel button and flipped eraser end

- **Value** — 5. Correcting a sign or exponent mid-equation without moving the hand to the toolbar is the single biggest speed gain in handwritten mathematics.
- **Problem** — Desktop `draw` offers temporary erasing via right-drag or pen barrel button, but Android input translation does not yet map stylus buttons or tail erasers.
- **In use** — Holding the stylus side button (`BUTTON_STYLUS_PRIMARY`) while touching down or dragging runs the Eraser tool temporarily from any active tool, then returns to the previous tool on release (including the press-before-button takeover from [[Pen tablets]]). Flipping a pen with a hardware tail eraser (`TOOL_TYPE_ERASER`) also erases automatically.
- **Size** — S. Map `AMOTION_EVENT_BUTTON_STYLUS_PRIMARY` and `AMOTION_EVENT_TOOL_TYPE_ERASER` in Android input translation to `PointerButton::Right` / temporary-eraser state.
- **Cost** — Start-up: none; frame time: none; binary: ~1 KiB.
- **Risk** — low. Reuses the existing right-drag temporary eraser in `core::editor`. Note: some OEM skins (such as ZUI 17) intercept single-click barrel shortcuts unless configured; hardware verification happens in [[T230 Touch and pen input on Android]].
- **Extends** — [[Pen tablets#Limits]] (no eraser end on desktop).
- **Dependency** — None; standard Android NDK `AMotionEvent` button/tool constants.
- **Budgets** — None at risk.

### P3 Hardware and software palm rejection

- **Value** — 5. Writing maths on an 11-inch glass slab requires resting the side of the palm on the screen continuously; even occasional false pans or stray marks break concentration.
- **Problem** — Even with `P1` routing finger drags to pan, a resting palm near the pen tip will pan the canvas or trigger a 2-finger undo unless explicitly suppressed.
- **In use** — Automatic, zero configuration: (1) while the stylus is hovering (`ACTION_HOVER_MOVE`) or touching down, all finger canvas gestures (pan, pinch, multi-finger tap) are suppressed; (2) a ~300 ms cooldown after pen lift prevents the lifting wrist from nudging the canvas; (3) Android 13+ `AMOTION_EVENT_FLAG_CANCELED` (`FLAG_CANCELED`) and `TOOL_TYPE_PALM` / oversized contact areas (`AXIS_TOUCH_MAJOR`) cancel any in-flight finger gesture cleanly without committing undo or pan.
- **Size** — M. Stateful palm-rejection filter in the Android input / shell gesture layer with unit tests covering hover-before-palm, palm-before-pen, lift cooldown, and `FLAG_CANCELED` rollback.
- **Cost** — Start-up: none; frame time: < 0.05 ms per motion event; binary: ~3 KiB.
- **Risk** — low. Contained in the Android touch/gesture layer; desktop input paths do not run it.
- **Extends** — [[Pen tablets#Limits]] (tablet input filtering).
- **Dependency** — None; standard Android 13+ NDK `MotionEvent` flags (target device runs Android 15).
- **Budgets** — None at risk.

### P4 Pen hover cursor and historical high-rate samples

- **Value** — 4. Seeing the exact ink width or eraser radius before the tip touches glass improves precision for subscripts and diagram vertices; historical samples keep fast strokes smooth.
- **Problem** — Without unpacking `AMotionEvent` history, Android delivers only one point per display VSync (60–90 Hz), turning fast loops and fractions into faceted polygons; without hover, the user guesses where the tip will land.
- **In use** — Hovering the stylus above the Lenovo Tab M11 draws a crisp thin ring at the hover position sized to the active width/eraser and tinted with the active palette colour. Drawing unpacks all `AMotionEvent_getHistorySize` samples with pressure and tilt into `RawEvent` ([[ADR-T162-1 RawEvent carries the backend records and the pen samples]]).
- **Size** — S. Loop over historical indices in `crates/draw-sys/src/android/input*` and draw a single overlay ring on `ACTION_HOVER_MOVE`.
- **Cost** — Start-up: none; frame time: < 0.1 ms overlay-only re-render for hover ring; binary: ~2 KiB.
- **Risk** — low. Reuses existing `RawEvent` pen sample batching and overlay-only redraw path ([[ADR-T24-5 Redraw budgets]]).
- **Extends** — [[Pen tablets#Limits]] (desktop pen hover and tilt).
- **Dependency** — None.
- **Budgets** — Keeps overlay-only re-render well under 2 ms ([[ADR-T24-5 Redraw budgets]]).

## Gestures

### G1 Two-finger pinch zoom and pan

- **Value** — 5. `draw` has an infinite canvas; without pinch zoom, zooming in for dense equations or out to view a whole derivation is impossible on a tablet.
- **Problem** — Zooming currently depends on mouse `Wheel` events (`InputEvent::Scroll`), and panning depends on `Space` or middle-drag.
- **In use** — Pinching two fingers zooms smoothly around the midpoint between the fingers (clamped to [[ADR-0013 World-space widths and zoom limits]]) while dragging both fingers pans simultaneously. A single finger also pans when `P1` is active. Tapping the zoom percentage badge resets to 100 % (`ResetView`) or opens Fit View (`FitView`) and the optional minimap toggle.
- **Size** — S. Track two active finger IDs in the shell gesture recogniser, emit camera pan + zoom deltas around the pinch midpoint, and reuse the cached document layer during the gesture.
- **Cost** — Start-up: none; frame time: reuses cached document layer texture ([[ADR-T26-1 Reuse the document layer during pan and zoom]]) so Mali-G52 stays under 16 ms; binary: ~2 KiB.
- **Risk** — low. Cleanly feeds existing `navigate::zoom` / pan mechanics without touching desktop mouse wheel handling.
- **Extends** — [[Infinite canvas, pan and zoom]] (currently wheel and `Space`/middle-drag only).
- **Dependency** — None.
- **Budgets** — Respects full re-render < 16 ms via cached-layer transform during active pinch ([[ADR-T26-1 Reuse the document layer during pan and zoom]]).

### G2 Two-finger tap undo and three-finger tap redo

- **Value** — 5. Muscle memory shared across Nebo, GoodNotes, Notability, Concepts, Krita and Infinite Painter; lets the non-writing hand undo a bad stroke instantaneously.
- **Problem** — Reaching up to the toolbar to tap Undo breaks rhythm dozens of times per page of mathematics.
- **In use** — A quick simultaneous 2-finger tap (down and up within 250 ms, < 12 dp finger travel, suppressed during stylus proximity/palm rejection `P3`) triggers `Command::Undo`. A simultaneous 3-finger tap triggers `Command::Redo`. A brief non-blocking pill ("Undo" / "Redo") flashes for ~600 ms near the top so accidental triggers are immediately visible.
- **Size** — S. Multi-touch tap state machine inside the gesture layer (disjoint from pinch once fingers move > 12 dp).
- **Cost** — Start-up: none; frame time: none except the existing undo/redo redraw; binary: ~1.5 KiB.
- **Risk** — low. Must guard carefully with `P3` (palm rejection) so a palm + finger never fires undo; unit-tested with synthetic touch traces.
- **Extends** — [[Undo and redo]] (currently `Ctrl+Z` / `Ctrl+Shift+Z` and 32 px toolbar arrows).
- **Dependency** — None.
- **Budgets** — None at risk.

### G3 Long press for quick selection and context actions

- **Value** — 3. Nice shortcut for moving or recolouring a single shape without switching to the Select tool, though switching via the dock is already one tap.
- **Problem** — Moving a recently drawn diagram box or equation block currently requires tapping Select, dragging, and tapping Pen again.
- **In use** — Holding a finger still on a shape for 450 ms (< 10 dp drift) selects that shape and opens the floating contextual bar (`M2`), or dragging immediately after the haptic/visual pulse moves it and returns to the prior tool on release. Restricted to finger (not stylus) so pausing the pen tip while thinking never triggers selection.
- **Size** — M. Timer-driven gesture state (waking the blocking event loop once at 450 ms) plus hit-test and transient tool switch.
- **Cost** — Start-up: none; frame time: one hit-test (< 1 ms per [[ADR-T14-1 Performance budgets]]); binary: ~2.5 KiB.
- **Risk** — medium. Adds a timer wake-up to the blocking event loop ([[ADR-T12-1 Blocking event loop with cached frame]]) and can still feel surprising if a user rests a finger on the canvas while reading.
- **Extends** — [[Editing tools]] (touch selection without switching tools).
- **Dependency** — None.
- **Budgets** — Idle CPU stays 0 % once the 450 ms timer completes or cancels on finger move/up.

### G4 Hold-at-end stroke shape recognition

- **Value** — 4. Drawing straight axes, boxes around final answers, and clean circles/ellipses without leaving the Pen tool is beloved in GoodNotes, Notability, Nebo and Samsung Notes.
- **Problem** — `draw` already implements shape recognition (`Command::RecognizeShape`, [[ADR-T109-1 Shape recognition on Z]], [[ADR-T117-1 Scored shape recognition with looser limits]]), but it is bound solely to the `Z` key and has no touch trigger.
- **In use** — At the end of a Pen stroke, holding the stylus tip still (< 8 dp movement) for ~350 ms before lifting automatically runs `Command::RecognizeShape`, snapping the stroke into a crisp line, rectangle or ellipse with a subtle accent pulse. Lifting normally commits the raw freehand stroke immediately with zero delay.
- **Size** — S. Dwell timer during an active Pen drag that invokes the existing `RecognizeShape` classifier; zero new geometry recognition code.
- **Cost** — Start-up: none; frame time: < 1 ms (existing recogniser); binary: ~1 KiB.
- **Risk** — low. Does not delay normal strokes at all (only triggers if the pen stays down and still), and undo reverts to the original freehand stroke or removes it cleanly.
- **Extends** — [[Drawing tools]] and [[ADR-T109-1 Shape recognition on Z]].
- **Dependency** — None.
- **Budgets** — None at risk.

## Touch targets and edge ergonomics

### T1 Density-scaled 48 dp touch targets and enlarged handles

- **Value** — 5. Without density-scaled touch targets, every toolbar button, swatch, grid stepper and resize handle is painful to hit on a 207 ppi screen.
- **Problem** — `src/shell/toolbar.rs` hard-codes `BUTTON_PX = 32.0` px and `FLY_BUTTON_PX = 24.0` px, and selection resize handles are sized for a precise mouse pointer. On the Lenovo Tab M11 (1920×1200, ~1.33×–1.5× scale), 32 px is only ~21–24 dp (~3.9 mm) — half of Material Design's 48 dp minimum.
- **In use** — On Android (touch UI mode), all interactive buttons use ≥ 48 × 48 dp hit boxes (36–40 dp visual chrome inside the 48 dp hit area) with ≥ 8 dp spacing between adjacent controls. Selection resize handles enlarge visually and use a 48 dp touch hit radius, and eraser/select hit tolerances scale cleanly with density. Desktop builds keep their exact 32 px strip unchanged.
- **Size** — M. Introduce density-scaled layout metrics (`UiMetrics` / touch mode parameters) in `crates/draw-app` UI layout and hit-testing without altering desktop constants.
- **Cost** — Start-up: none; frame time: none; binary: ~3 KiB.
- **Risk** — low. Parameterising layout metrics keeps desktop pixel-identical while guaranteeing Material Design 3 touch ergonomics on every Android DPI bucket.
- **Extends** — [[Toolbar#Limits]] (fixed pixel layout) and [[ADR-T91-1 Resize handles and scale rules]].
- **Dependency** — None; reads display density already provided by the platform layer (`dpi`).
- **Budgets** — None at risk.

### T2 Screen-edge safe zones and system gesture exclusion

- **Value** — 4. Writing a margin note near the left or right bezel only to trigger Android's Back gesture and lose focus is one of the most frustrating tablet bugs.
- **Problem** — Android 15 uses edge-to-edge rendering and gesture navigation (left/right inward swipe = Back, bottom swipe = Home, top swipe = Notification shade). Placing buttons under system bars or ignoring edge exclusion breaks both UI taps and margin writing.
- **In use** — All floating UI islands inset cleanly inside Android `WindowInsets` (status bar, gesture pill, cutouts). When the Pen tool is active, the Android view registers `setSystemGestureExclusionRects` along the middle writing band of the left and right edges (within Android's 200 dp per-edge limit), and the infinite canvas lets the user pan any edge comfortably inward.
- **Size** — S. Query `WindowInsets` in the Android platform shim and pass safe insets into UI layout; set exclusion rects on layout/orientation change.
- **Cost** — Start-up: none; frame time: none; binary: ~1.5 KiB.
- **Risk** — low. Standard Android 15 edge-to-edge practice; desktop safe insets are simply zero.
- **Extends** — [[Toolbar#Limits]] (viewport edge placement).
- **Dependency** — None; standard Android SDK/NDK insets APIs in the Android platform crate.
- **Budgets** — None at risk.

## Toolbar, popovers and menus

### M1 Compact floating dock toolbar with colour and width popover

- **Value** — 5. Gives immediate, spacious touch access to the tools, colours, widths and helpers used every minute, while preserving > 90 % of the canvas for handwriting.
- **Problem** — Desktop `draw` puts 28 buttons (32 px) in one non-scrolling vertical strip and hides stroke width (`[`/`]`) and smoothing (`S`) on the keyboard. That overflows on tablet portrait/split-screen and leaves width unreachable.
- **In use** — A translucent rounded island (matching [[ADR-T126-1 Menus drawn as translucent rounded islands]] and [[ADR-T51-1 One theme file with every colour]]) sits docked inside the top safe zone in landscape:
  - **Core tools:** Pen, Shapes group (Line/Arrow/Rect/Ellipse/Grid popover, showing active shape icon), Eraser, Bucket, Select, Text.
  - **Style controls:** 3–6 palette colour dots + active width indicator; tapping the active Pen or style pill opens a compact popover with all 6 palette swatches, stroke-width presets (`−`/`+` or 5 size dots), anti-tremor smoothing cycle, and Snap (`X`, `#`) / Numbering (`N`) toggles. When Grid is active, the popover shows 48 dp `cols`/`rows` steppers (`GridCols`/`GridRows`).
  - **History & utilities:** Undo, Redo, Page pill (`1/6`, opens `M4`), Zoom pill (`100%`, tap for Reset/Fit/Minimap), Overflow `⋯` (opens `M3`), and a Collapse button (`ToggleToolbar`) that folds the dock into one unobtrusive corner pill.
- **Size** — M. New tablet toolbar/popover layout module alongside the desktop strip, sharing `ButtonKind` / `Command` dispatch and `ui_shapes` island rendering.
- **Cost** — Start-up: none; frame time: < 0.2 ms in overlay pass; binary: ~10 KiB.
- **Risk** — low. Desktop keeps `src/shell/toolbar.rs` untouched; tablet UI reuses the exact same `Command` enum and theme tokens.
- **Extends** — [[Toolbar#Limits]] (no width/smoothing indicator, non-scrolling fixed strip).
- **Dependency** — None.
- **Budgets** — Overlay-only re-render stays well under 2 ms ([[ADR-T24-5 Redraw budgets]]).

### M2 Floating contextual selection bar

- **Value** — 4. Editing a selected equation or diagram (duplicate, recolour, delete, lock, align) becomes one tap right next to the pen instead of hunting through menus.
- **Problem** — `Copy`, `Cut`, `Paste`, `Duplicate`, `DeleteSelection`, `LockSelection`, `Align`, `Distribute`, and Z-order commands have zero buttons on the desktop toolbar — all are keyboard-only today.
- **In use** — Whenever the selection is non-empty and no drag is active, a compact translucent island floats just above (or below, clamped inside safe insets) the selection's screen bounding box. Primary row (48 dp buttons): **Duplicate**, **Copy**, **Cut**, **Colour swatch** (opens 6-colour strip), **Lock**, **Delete**, and **`⋯` overflow** (Paste, Select All, Raise/Lower/To Top/To Bottom, Align Left/Right/Top/Bottom, Distribute Row/Column). Tapping empty canvas cancels the selection (`Cancel`).
- **Size** — M. Pure layout function `selection_bar(selection_screen_bounds, safe_insets)` plus hit routing and overlay drawing using `ui_shapes`.
- **Cost** — Start-up: none; frame time: < 0.1 ms overlay pass when selection is non-empty; binary: ~6 KiB.
- **Risk** — low. Drawn purely in the overlay layer, visible only when shapes are selected, never interferes with pen writing.
- **Extends** — [[Editing tools]] and [[Shortcuts and macros#Limits]].
- **Dependency** — None.
- **Budgets** — Overlay-only re-render stays under 2 ms ([[ADR-T24-5 Redraw budgets]]).

### M3 Touch-friendly command palette and document menu

- **Value** — 4. Guarantees that every infrequent command in `BINDINGS` (Save, Export PNG, Export SVG, Clear All, Unlock All, Align/Distribute, Snapping, Numbering, Smoothing) has a clean touch path without cluttering the writing dock.
- **Problem** — `CommandPalette` ([[ADR-T111-1 Command palette as a modal editor state]]) currently responds only to keyboard input (`Ctrl+Shift+P`, typing, `↑`/`↓`, `Enter`, `Esc`) and drops all pointer events (`PointerDown => false`).
- **In use** — Tapping the `⋯` button on the dock opens a centred translucent sheet with: (1) quick document actions at the top (`Save .draw`, `Export PNG`, `Export SVG`, `Clear page`, `Unlock all`, `Draw with finger` toggle), (2) category filter chips (`All`, `Tools`, `Style`, `Edit`, `View`, `Helpers`), (3) an optional search box (tap to summon Android IME and reuse `command_palette::rank`), and (4) a finger-scrollable list of 48 dp tappable command rows. Tapping a row runs its `Command` and closes the sheet; tapping outside dismisses it.
- **Size** — M. Extend `CommandPalette` / shell modal overlay with pointer hit-testing, vertical scroll offset, category chip filter, and touch-sized row geometry on Android.
- **Cost** — Start-up: none; frame time: < 0.3 ms while open (modal); binary: ~6 KiB.
- **Risk** — low. Additive pointer handling on the existing modal state; keyboard navigation on desktop remains identical.
- **Extends** — [[ADR-T111-1 Command palette as a modal editor state]] and [[Shortcuts and macros#Limits]].
- **Dependency** — None.
- **Budgets** — None at risk.

### M4 Page switcher and background layer drawer

- **Value** — 4. Multi-page problem sets and annotated PDF sheets need effortless page navigation and background selection without losing 200 px of toolbar height.
- **Problem** — Desktop `draw` puts 6 page buttons at the bottom of the left strip ([[ADR-T125-1 Six pages, one button per row]]) and silently drops buttons that do not fit the viewport height. There is no UI yet for background layers ([[T228 Background image layer]], [[T233 PDF pages as backgrounds]]).
- **In use** — The dock displays a compact `1 / 6` page pill with `<` and `>` step buttons when space allows. Tapping the pill opens a slide-down/popover drawer showing large 48 dp+ page tiles with the existing `Current` / `Used` / `Empty` visual states ([[ADR-T124-1 Ten pages and a switcher under undo and redo]]), plus a Background row ready for blank/dot-grid guides and PDF/image page backgrounds from T228/T233.
- **Size** — M. Drawer layout, page tile hit-testing, and clean extension point for T228/T233 background metadata.
- **Cost** — Start-up: none; frame time: < 0.2 ms while open; binary: ~4 KiB.
- **Risk** — low. Uses existing `Editor::page()`, `Editor::page_has_shapes()`, and `Command::GoToPage(usize)`.
- **Extends** — [[Toolbar#Limits]] and [[ADR-T125-1 Six pages, one button per row]].
- **Dependency** — None for pages; T228/T233 plug into the background row later.
- **Budgets** — None at risk.

### M5 Optional radial quick menu

- **Value** — 2. Power-user luxury (like Krita's Pop-up Palette or Concepts' wheel), but `M1` + `P2` + `G2` already cover the top 95 % of rapid switches with less visual complexity.
- **Problem** — Switching between Pen, Eraser, Select and 3–4 colours while working at the far corner of the canvas still requires a small arm movement to the docked bar.
- **In use** — Double-tapping a floating corner pill (or tapping — not holding — a secondary stylus button if present) opens a 6-slice radial ring centred on the pointer (Pen, Shapes, Eraser, Select, Undo, Colour cycle); dragging across a slice and releasing activates it in one stroke.
- **Size** — M. Radial hit-testing, sector rendering in `ui_shapes`, and non-conflicting activation trigger.
- **Cost** — Start-up: none; frame time: < 0.2 ms while open; binary: ~5 KiB.
- **Risk** — medium. Introduces a second menu paradigm to maintain alongside `M1`/`M2`/`M3` and risks trigger conflicts with stylus barrel erase (`P2`).
- **Extends** — [[Toolbar#Limits]].
- **Dependency** — None.
- **Budgets** — None at risk.

## Text and TeX entry

### K1 On-screen keyboard integration and TeX formula accessory bar

- **Value** — 4. `draw`'s native Latin Modern Math TeX typesetting ([[TeX formulas]]) is a major differentiator over plain drawing apps, but typing `\frac{a}{b}` on a stock Android keyboard without a symbol strip is agonising.
- **Problem** — `draw` currently relies on physical `KeyDown` / `Char` events and `Ctrl+]`/`Ctrl+[` / `Ctrl+Enter` inside text edit mode ([[ADR-T29-2 Text edit mode]]). On Android, tapping with the Text tool does not open the soft keyboard, the keyboard can cover the edited block, and `\`, `{`, `}`, `^`, `_`, `$` are buried two layers deep on Gboard.
- **In use** — Tapping the canvas (or an existing text block, shape or grid cell) with the Text tool opens Android's IME, smoothly shifts the view so the active text box sits comfortably above the keyboard, and docks a single 48 dp accessory bar right above the IME containing: `$`, `$$`, `\`, `{ }`, `^`, `_`, `\frac{}{}`, `\sum`, `\int`, a `αβ` Greek/symbol popover, text-size `A−`/`A+`, Paste, Cancel, and **Done**.
- **Size** — M. Android JNI / `InputMethodManager` bridge for text commit & backspace, IME inset height observation (`WindowInsets.Type.ime()`), and the accessory bar overlay dispatching `InputEvent::Char` / text-edit commands.
- **Cost** — Start-up: none; frame time: < 0.2 ms while typing; binary: ~8 KiB.
- **Risk** — medium. Android soft keyboard composition (pre-edit spans, swipe typing, Gboard vs ZUI 17 OEM keyboards, fluctuating IME inset animations) is historically the trickiest part of NDK-based apps.
- **Extends** — [[Text blocks]] and [[TeX formulas]].
- **Dependency** — None beyond Android platform JNI / `InputMethodManager` in [[T229 Android platform]].
- **Budgets** — None at risk.

### K2 Handwriting-to-TeX conversion button

- **Value** — 2. Convenient for exporting typed LaTeX from scribbled notes (the owner's current Nebo workflow), but not essential when `draw` already keeps crisp vector ink and supports typed `$…$` formulas via `K1`.
- **Problem** — Handwritten equations stay as vector strokes rather than converting into typeset TeX formulas.
- **In use** — Select strokes with Lasso/Select and tap "Convert to TeX" on the selection bar to replace the ink with a `$…$` text block.
- **Size** — L. Requires integrating, bundling, or calling an offline mathematical handwriting recognition neural model (stroke segmentation + symbol/2D-grammar parser).
- **Cost** — Start-up: +200–600 ms model load; frame time: 50–300 ms inference per conversion; binary: +15–50 MiB for weights and runtime.
- **Risk** — high. Directly violates [[ADR-0014 Minimal dependencies and no unsafe]] (external ML runtime) and [[ADR-T82-1 Shipped binary limit of 20 MiB]], and duplicates `I3 Handwriting to TeX` which the owner already rejected in [[Feature proposal]].
- **Extends** — [[TeX formulas]].
- **Dependency** — Would require an ML inference runtime and bundled model weights (new ADR + raising the 20 MiB binary limit).
- **Budgets** — Breaks [[ADR-T82-1 Shipped binary limit of 20 MiB]] and [[ADR-0014 Minimal dependencies and no unsafe]].

## Layout modes: portrait, split-screen and one-handed use

### L1 Adaptive portrait and split-screen toolbar reflow

- **Value** — 4. Solving competitive-programming or university problem sets on an 11-inch tablet often means Android split-screen: PDF problem statement on the left half (~640–720 dp), `draw` on the right half (~640–720 dp or ~550 dp in 40/60 split), or portrait mode on a lap.
- **Problem** — A fixed landscape toolbar either clips off-screen or consumes two full rows in narrow portrait and split-screen windows, starving the writing area.
- **In use** — Layout reacts automatically to `InputEvent::Resize` using Material 3 window-width breakpoints:
  - **Landscape (Expanded, ≥ 840 dp):** full single-row top dock with individual tool buttons, 6 colour dots, width pill, undo/redo, page pill, zoom pill, `⋯` and collapse.
  - **Portrait (Medium, 600–839 dp):** tightened single-row dock grouping geometric tools into one Shapes popover and showing 3 favourite colours + expandable palette dot.
  - **Split-screen (Compact, < 600 dp):** minimal 5-target floating bar (Pen, Eraser, Colour/Width dot, Undo, `⋯`) plus 1-tap hide-to-pill so the narrow canvas remains almost 100 % open for maths.
- **Size** — S. Three layout presets selected from viewport width in dp inside the tablet toolbar module, pure functions tested with unit tests at 1440 dp, 800 dp and 540 dp widths.
- **Cost** — Start-up: none; frame time: none (recomputed only on `Resize`); binary: ~2 KiB.
- **Risk** — low. Pure layout branching over the same `Command` buttons; zero impact on desktop.
- **Extends** — [[Toolbar#Limits]] (clips on narrow/short windows).
- **Dependency** — None.
- **Budgets** — None at risk.

### L2 Movable dock edge and left/right-handed mirror

- **Value** — 3. Comfort multiplier for left-handed writers (who otherwise brush right-anchored controls) and for portrait one-handed thumb access.
- **Problem** — A fixed toolbar position inevitably sits under someone's resting wrist or far from the thumb holding the tablet in portrait.
- **In use** — Dragging the dock's grip handle (or choosing **Dock: Top / Left / Right** in `⋯`) snaps the toolbar island to the chosen edge inside safe insets, and mirrors the Undo/Redo and Page pill ends so the dominant writing wrist rests on clean canvas while the non-dominant thumb reaches Undo and Tools effortlessly.
- **Size** — S. Persist a 3-way dock edge enum (`Top`, `Left`, `Right`) and a `handedness` mirror flag in the tablet UI layout.
- **Cost** — Start-up: none; frame time: none; binary: ~1.5 KiB.
- **Risk** — low. Pure geometry transform of the existing `M1` island.
- **Extends** — [[Toolbar#Limits]].
- **Dependency** — None.
- **Budgets** — None at risk.
