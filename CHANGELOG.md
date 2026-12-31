# Changelog

All notable changes to draw are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- With the mouse or a pen tablet, keep still at the end of a stroke to turn
  it into a line, a rectangle or an ellipse. `Ctrl+Z` gives the stroke back.
- The diagnostics log sums the session into segments (zoom band, tool,
  page, document size) with frame time percentiles, and `Ctrl+Shift+M`
  drops a numbered mark that starts a new segment.
- Beside each dump draw writes a small `report-<time>-<reason>.txt`, the
  first file to attach to a bug report; `draw --report A.txt [B.txt]`
  prints a report or compares two of them, without opening a window.
- `draw --trace-export dump.log out.json` turns a dump into a Chrome JSON
  trace to open in Perfetto.
- The first parts of a native Windows platform in `draw-sys`: the window
  thread and message loop, a Direct3D 11 GPU, keyboard, pointer, pen with
  pressure and the clipboard, tested on a Windows CI job.
- `draw.exe` opens the Windows platform: no console window (the
  command-line modes print to the terminal they were started from), an
  embedded manifest (Per-Monitor V2, UTF-8, long paths), clean exit and
  log-off autosave flush with a native fault minidump (`crash.dmp`), and
  a start-up check that needs Windows 10 1809 or later and falls back to
  the WARP software renderer when no GPU device works.
- Windows end-to-end test harness (`tests/e2e_windows.rs`, `scripts/e2e.ps1`,
  `--e2e-frame` read-back hook, nightly `e2e-windows` job) and a
  `windows-ci` release gate in `scripts/release.sh`.
- Windows packaging and release workflow: hardened self-contained `draw.exe`
  (`+crt-static`, CFG, `/CETCOMPAT`, embedded icon and version resource),
  per-user WiX MSI installer with `.draw` file association and Start menu
  entry, portable zip, SignPath signing, and winget/Scoop manifests.
- `Ctrl+Shift+C` with nothing selected copies the view (what `Ctrl+E`
  would write) to the clipboard as a PNG; `Ctrl+A` then `Ctrl+Shift+C`
  copies the whole drawing.
- Inside a Flatpak that cannot write the files folder, draw warns at
  startup that saves and exports would vanish, and names the
  `flatpak override` that fixes it.
- `draw --detach [file.draw]` launches the window in a detached background
  process and returns the shell prompt immediately (Linux and Windows).
  `-d` is its short form, and a file that cannot be used is reported in
  the terminal before anything starts.
- User documentation site in `site/` built with mdBook and published to
  GitHub Pages on `v*` tags (and `workflow_dispatch`), with generated
  shortcut tables and CLI flags checked against `draw --help`.
- `scripts/agent-audit.py` measures agent sessions from their transcripts:
  the files read and searched, what was looked for and why, the context
  each result added and what each session re-sent
  (`docs/process/Agent Audit.md`).
- Text blocks render inline Markdown styles (`**bold**`, `*italic*`,
  `***bold italic***`, `` `code` `` with a subtle band, and `~~struck~~`)
  and fenced code blocks (` ``` ` / `~~~`), on screen and in PNG/SVG
  exports.
- `draw --from-md` converts full CommonMark + GFM: ATX and setext
  headings, hard/soft line breaks, inline styles, fenced and indented code
  blocks, blockquotes, ordered/unordered/task lists (`□` / `■`), links
  with code-styled URLs, image placeholders, GFM tables (as filled-header
  grids), and thematic breaks (new page, or a line inside containers).
- A page can hold a locked background image behind every stroke
  (`draw page.png`, `draw --background page.png [file.draw]`), drawn under
  all shapes, saved inline in `.draw` files (version 1) and snapshots, and
  included in PNG and SVG exports.
- Android build, packaging, and CI infrastructure: `aarch64-linux-android`
  `cdylib` target, Gradle `NativeActivity`
  project in `packaging/android/`, `scripts/android.sh` (`check`, `build`,
  `install`, `log`), and an `android` CI job uploading the debug APK.
- Android `Platform` backend in `crates/draw-sys/src/android/`: zero-dep
  NDK `NativeActivity` glue, EGL surface lifecycle over `ANativeWindow`
  with device-loss recovery, pause/stop autosave flush, safe-area inset
  math, app storage and SAF hooks, and keyboard/mouse input baseline.
- Android touch and pen input arbitration (`src/shell/touch.rs`): pen
  draws while fingers pan/zoom (with optional `finger_draws` toggle),
  barrel button and flipped tail eraser, hardware/software palm rejection
  with grace window, hover cursor ring and historical high-rate pen
  samples, two-finger pinch-zoom/pan, two/three-finger tap Undo/Redo, and
  hold-at-end stroke shape recognition.
- Adaptive tablet touch interface (`src/shell/tablet_ui.rs`, previewable on
  desktop with `--tablet-ui`): density-scaled `48 dp` touch targets and
  enlarged resize handles, safe-inset clamping and system gesture
  exclusion rects, movable floating dock (`Top`/`Left`/`Right` and
  handedness mirroring) with Style/Shapes/Zoom/Pages popovers, contextual
  selection bar, and a touch-friendly scrollable command palette.
- The tablet interface draws vector icons instead of text abbreviations,
  with group dividers, round colour swatches and a highlighted active tool.
- On Android the Text tool opens the soft keyboard, and a TeX bar above it
  (`$`, `\frac`, `\sum`, Greek letters, text size, Paste, Cancel, Done)
  helps to type formulas; the view moves so the text stays visible.
- On Android the open drawing saves itself, 2 s after a change and when the
  app is paused, and opens again at the next start.
- Tablet: a **Drawings** screen with a preview of each drawing, to open,
  start, rename, duplicate and delete them; a deleted drawing can be brought
  back with **Undo**.
- Tablet: the name of the drawing in the dock opens a menu with rename, new
  drawing, all drawings, duplicate, fit to screen, settings and all commands.
- Tablet: an **Export** menu writes the whole page, the screen or the
  selection as PNG (optionally transparent), SVG or `.draw`; on Android it
  goes to the gallery, a folder or the share screen.
- Tablet: short messages say what an action did or why it failed, with
  **Undo** or **Try again** when it helps.
- On Android the Back key and gesture close what is on top, one thing at a
  time; on the bare canvas they open the Drawings screen.
- A drawing holds up to 500 pages. In the tablet interface pages can be
  added, duplicated, moved, cleared and deleted, with undo, from page
  buttons in the corner and a **Pages** panel with previews.
- On Android a PDF opens as pages to write on: choose its pages, in a new
  drawing or in the open one.
- Tablet: a **+** menu brings in a photo, a picture from the camera, an
  image file, PDF pages or what draw copied. Images are ordinary objects,
  several per page, that can be resized, cropped and locked.
- Page images and other images can be shown as dark paper, so that light ink
  is readable on a white scan.
- The eraser has an area, shown as a circle at the tip of the pen, finger
  or mouse: it grows when the hand moves fast and shrinks when it slows
  down, and every shape it touches is erased.
- Scribbling over something with the pen tool erases it, and the scribble
  with it. One undo brings it back and leaves the scribble as ink.
- Tablet: a **Settings** panel for what a finger does, the place of the dock,
  the writing hand, anti-tremor, dots and snapping to other shapes; draw
  remembers them when it closes.
- On Android, copy and paste work with other apps, for text and images, and
  **Copy image** copies the page, the screen or the selection as a picture.
  The clipboard is read only when you paste.
- Tablet: tapping the tool in use opens its options: width and anti-tremor
  for the pen, **Clear the ink on this page** for the eraser, and names,
  fill, **Keep proportions** and numbering for the shapes.
- While a text is open, part of it can be selected: with `Shift` and the
  arrows, by dragging, with `Ctrl+A`, or a word or a line with a double or
  triple click. Typing replaces it, and `Ctrl+C` and `Ctrl+X` copy and cut
  it to other apps. `Ctrl` moves and deletes by words.
- Tablet: selected text has handles at its ends and a bar with **Cut**,
  **Copy**, **Paste** and **Select all**; a double tap selects a word.
- On Android, draw is offered when a PDF, an image or a `.draw` file is
  opened in another app, and when a PDF or an image is shared: a PDF opens
  the page chooser, an image starts a drawing, and a `.draw` is copied into
  the drawings.
- On Android, holding a finger still on the canvas opens a menu there:
  **Paste here**, **Select all**, **Insert image** and, on a locked shape or
  image, unlock only that one.
- Tablet: **All commands** is one list by group, with a search field that
  opens the soft keyboard when tapped. Shortcuts show only with a keyboard
  attached.
- Tablet: **Gestures** in the drawing menu lists what the pen and the
  fingers do, with the present settings.
- A study tool can open draw beside itself and name a question: draw turns
  to the page of that question and gives the drawing and a picture of the
  page back while it stays open. On Linux and Windows the flags `--session`,
  `--session-document`, `--question` and `--session-picture` do the same.
- In such a session the drawing keeps when each pen stroke started and
  ended, and the writing time of the erased ones.
- On Linux and Windows, `draw file.pdf` opens the pages of a PDF to write on,
  in a build with the `pdf` feature and with the PDFium library installed.
  The packages have neither.

### Changed

- New saves and PNG and SVG exports go to `~/Documents/draw` (the
  documents folder of `xdg-user-dirs`, e.g. `~/Documentos/draw`), created
  when missing, instead of straight into `~`. Files already in `~` stay.
- `Ctrl+Z` in an open text takes back the last change instead of throwing the
  whole edit away, and `Ctrl+Shift+Z` or `Ctrl+Y` brings it back.
- `README.md` is now a short overview pointing to the documentation site.
- `draw file.draw` opens an empty file as a new drawing, like a missing
  one, and the first `Ctrl+S` writes it; before, it was refused.
- Drawings with more than six pages, blank pages at the end, images as
  objects or dark paper are saved as `.draw` file version 2, which older
  builds refuse with a message. A drawing with stroke times is version 3,
  which they refuse too. Every other drawing is still written as version 1.
- Only the images of the pages near the current one are kept uncompressed,
  so drawings with dozens of page images use much less memory.

### Fixed

- On Android, small pen marks are drawn: a dot, a comma or a tiny ring
  under 16 dp was taken for a tap.
- A light tap of the pen leaves a dot of the chosen width, not a quarter
  of it.
- On Linux, draw now wakes by itself to save after a pause and to hide a
  message whose time is over.
- On Android, a drawing of hundreds of PDF pages no longer closes draw when
  the drawings screen opens. It opens, saves and turns pages much faster,
  and a PDF converts several times faster.
- On Android, all the chosen pages of a PDF join the drawing: only the
  first one arrived.
- `draw.exe` shows its frames: the window stayed blank on Windows, as
  nothing presented what was drawn.
- The Flatpak can write to the home again: without a filesystem grant,
  saves and exports were written inside the sandbox and vanished when draw
  closed.

- A grid dragged while panning extremely far no longer puts invalid
  numbers into the editor; a shape too large to represent is not created,
  and a file holding one is refused with the line number.
- `.draw` files and snapshots with Windows (CRLF) line endings open like
  any other; draw still writes LF.
- X11 EGL fallback terminates its `EGLDisplay` before closing the X11
  connection, and `libXi` calls are serialized across threads, fixing
  crashes in the X11 test suite.
- Rotating an Android tablet redraws the whole canvas and dock at the new
  size, without black bands, a seam or a clipped dock.

## [2.0.2] - 2026-11-27

### Fixed

- The X11 input tests get raw pointer motion on the Ubuntu CI runners as
  well, so the checks of a release pass there again; 2.0.1 was tagged
  while CI and the Nightly were red on the pen pressure test alone. No
  change to the app itself.

## [2.0.1] - 2026-11-25

### Fixed

- One click with the Select tool on a text block (or any shape) shows its
  selection and resize handles at once; before, the handles only appeared
  after a small drag, which got in the way of turning a block into a graph.
- On native Wayland the window has its title bar and frame again on KDE
  Plasma, sway, Hyprland and other compositors that draw decorations, and
  it opens at 1280×800 like on X11, so the whole toolbar fits; since 2.0.0
  it had no title bar and opened at 640×480, cutting off the colours.
- On X11 with a hardware GPU (`--backend x11`, Xwayland or Xorg) the window
  shows the canvas and the toolbar and redraws after a resize; since 2.0.0
  it stayed black because GLX picked a single-buffered config.
- On X11 (`--backend x11`, also under Xwayland) a pen stroke follows the
  pen pressure again; it was drawn as a thin line of one width because
  raw motion stopped while the pen touched the tablet. `--log debug` names
  each pen device and its pressure axis.
- On X11 an idle frame waits its full 16 ms instead of waking early on
  events the app ignores, such as the ones a buffer swap causes.

## [2.0.0] - 2026-11-18

### Added

- `draw --from-md FILE.md [OUT.draw]` converts Markdown notes into a `.draw`
  file without opening a window, keeping headings (by text size) and TeX
  formulas (`$...$` and `$$...$$` blocks), splitting pages on `---`, and
  stripping unsupported formatting.
- Self-hosted packaging support for NixOS (flake), Arch Linux (AUR `PKGBUILD`),
  Fedora COPR (`draw.spec`), and static Flatpak OSTree repositories.

### Changed

- Removed the vendored `miniquad` fork and `macroquad` dependency; `draw` now
  runs exclusively on its own native `draw-sys` (Wayland and X11) and
  `draw-gfx` (OpenGL ES 3.0) backends, and `--platform` is removed.
- X11 is supported again: the deprecation notice and the planned removal
  are gone, and the README and the packages say so.
- The release script `scripts/release.sh` runs the checks and the
  end-to-end suite on Wayland and on X11 before it packages.
- The source has no `dyn` outside a short allow-list, and matches on enums
  list their variants; both are checked by the build.
- The code is a cargo workspace of five crates (`draw-types`, `draw-core`,
  `draw-gfx`, `draw-sys` and `draw`); the compiler enforces where `unsafe`
  may appear, and the module paths and the binary are unchanged.
- `draw --help` and `--version` answer before anything else starts, unknown
  flags are refused with exit code 2, and the `DRAW_*` variables are
  documented in a Debugging section of the README.
- The TeX code is split into five modules under `core/tex/`; the output is
  unchanged.
- Inside the core, lengths, zoom and ids have their own types, and a new
  control automaton (`machine/`) owns the modal state, the pages, the view
  and the gestures; the editor queues effects that the shell carries out,
  and the core never reads the clock. A model-based test checks the
  automaton against a reference model.
- The text tool and the select tool keep their states in enums of the
  automaton: an open text block is new, a re-opened block or the text of a
  shape, and a select gesture is idle, a marquee, a move or a resize, so a
  state the code does not mean cannot be built. Saved snapshots load as
  before.
- The settings that were environment variables are command-line flags, and
  draw reads no `DRAW_*` variable any more: `DRAW_LOG=debug` is `--log
  debug`, `DRAW_MSAA=off` is `--msaa off`, `DRAW_FRAME_TIMES=1` is
  `--frame-times`, `DRAW_BACKEND=x11` is `--backend x11`,
  `DRAW_SKIP_PREFLIGHT=1` is `--skip-preflight` and `DRAW_TABLET=off` is
  `--tablet off`. A bad value or an unknown flag is refused with exit code 2
  instead of being replaced by the default.
- CI measures line coverage and fails when a module drops below its
  recorded value.
- The menus have a new look, after the status bar: the tool strip is made of
  translucent rounded islands, and the command palette and the shortcut
  sheet are islands with rounded rows, key caps and topic pills. The tools
  are still the letters of their keys, and every colour comes from the
  theme, with new `MENU_*` tokens.
- Everything draw puts on screen (the drawing, the minimap, the frame
  cache, the menus and the UI text) goes through one `Gpu` interface, with
  macroquad as its only implementation; the pixels are unchanged.
- `draw-sys` loads system libraries with `dlopen` behind safe wrappers;
  every `unsafe` block is covered by a test, and a nightly CI job runs
  them under the address and thread sanitizers.
- `draw-sys` opens an OpenGL ES 3.0 context through EGL (on a window or
  headless) or GLX, and `draw-gfx` implements the `Gpu` interface over it
  with a checked GL function table; the app does not use it yet.
- Input, the clipboard, the pen and the main loop go through one
  `Platform` interface, with macroquad as its only implementation. The
  diagnostic dump names letter keys `Letter('Z')` and unlisted keys
  `Other(n)`.
- The app runs as one loop generic over the `Platform` and `Gpu`
  interfaces, picked in `main`; the GPU state lives in the loop instead of
  thread-locals, and a source check keeps macroquad inside its two
  interpreters apart from a short list that the cutover removes. The pixels
  are unchanged.
- A fuzz test drives the app's main loop with random keyboard, pointer and
  pen input and no window; the nightly CI job runs it with 20 000 cases.
- A Nix flake packages draw for NixOS (`nix build`, `nix run`) with its
  runtime libraries wrapped.
- `draw-gfx` includes a pure retained renderer that tessellates shapes
  into chunks keyed by revision and zooms them with analytic
  anti-aliasing under a camera uniform.
- The native X11 platform in `draw-sys` supports windows, keyboard with
  autorepeat, pointer, wheel, XInput2 pressure, PRIMARY and CLIPBOARD
  selections, and clean shutdown on signals.
- `--platform native` runs the app over the native X11 or Wayland backend and
  OpenGL ES GPU without macroquad.
- The native Wayland backend in `draw-sys` handles window creation,
  protocol states, seat keyboard with client-side repeat via xkbcommon,
  pointer, tablet pressure, and clipboard data devices.
- `--renderer layers|retained` draws the document (shapes, text,
  formulas, labels and grid indices) through cached retained chunks under
  the camera uniform using parallel tessellation.

## [1.6.0] - 2026-11-12

### Added

- Files: `Ctrl+S` writes every page to `draw file.draw` (the file named on
  the command line) or to `~/draw-<date>-<time>.draw`, and `draw file.draw`
  opens it. Newer or damaged files are refused, never overwritten.
- Six pages: `Alt+1`…`Alt+6` switch canvases, each with its own shapes,
  view and undo history. A switcher under the undo and redo buttons, one
  per row like the colours, shows 1–6 (current filled, pages with a drawing
  marked, empty dimmed) and a click goes to the page; it needs a window
  about 1000 px tall.
- `Ctrl+Shift+E` exports the whole drawing to an SVG in `~`.
- `Ctrl+Shift+C` copies the selection to the clipboard as an image.
- User macros in formulas: `\newcommand` and `\renewcommand` with `#1`…`#9`
  in any text block apply to every formula.
- `?` opens a shortcut sheet: `←`/`→` change page, `1`–`9` jump to a topic,
  `Esc` closes it.

### Changed

- `Z` forgives sloppier strokes: wobbly or gently curved lines, circles that
  do not close, overshoot or end in a tail, rectangles with rounded or
  missing corners. It still leaves scribbles, triangles and open arcs alone,
  and a stroke that fits a rectangle and an ellipse equally well.
- The toolbar, command palette, shortcut sheet and page switcher are drawn
  in the bundled text font on whole pixels, sharper than before.
- A graph typed with `Ctrl+L` that has no cycle is drawn in layers even
  when it is a forest: each tree from its first node, side by side. Only
  a cycle sends it to the circle.
- A self-loop in a graph (`1 1 12`) is drawn as a loop on its node, with
  its weight beyond it; before, it was skipped.
- Edges between the same two nodes (`1 3 4` with `3 1 2`) are drawn side
  by side, each weight on the outer side of its line, so the arrows and
  weights no longer overlap.

### Fixed

- The command palette and the shortcut sheet showed empty boxes for the
  arrow keys and the degree sign; they now read `Left`, `Right`, `Up`,
  `Down` and `45-degree`.
- On a circle layout, the weight of an edge running exactly from the
  upper right to the lower left could land on a node; it now always sits
  above the edge.

## [1.5.0] - 2026-11-11

### Added

- A diagnostics log that is always on: `~/.local/state/draw/draw.log`
  (at most 1 MiB) records start-up, devices and anything unusual, and
  the last moments before a crash, a doubled key or a key-repeat burst
  are saved to a dump file. `Ctrl+Shift+L` saves one on demand.
  `DRAW_LOG` sets how much is logged. Typed text is never recorded.
- Editor snapshots for bug reports: `Ctrl+Shift+S` saves the whole
  editor state to `~/.local/state/draw/snapshots/`, and
  `DRAW_SNAPSHOT=<file>` starts draw from one.
- More TeX in formulas: the Hebrew letters `\aleph` `\beth` `\gimel`
  `\daleth`; the rest of the Greek letters (`\varkappa`, `\varGamma`…
  `\varOmega`, `\Alpha`…`\Chi`); trigonometric and hyperbolic functions
  (`\sin`…`\arccsc`, `\sinh`…`\csch`); named operators with limits
  (`\limsup`, `\liminf`, `\inf`, `\sup`, `\det`, `\Pr`), more named
  functions (`\exp`, `\dim`, `\ker`, …) and `\operatorname{…}` /
  `\operatorname*{…}`; and the alphabets `\mathrm`, `\mathit` and
  `\mathnormal` next to `\mathcal`.
- More math alphabets: `\mathbf`, `\boldsymbol`, `\bm`, `\mathbb`,
  `\mathds`, `\mathfrak`, `\mathscr` (capitals only: the font has no
  script lowercase), `\mathsf` and `\mathtt`.
- More symbols in formulas: set and logic symbols (`\implies`,
  `\setminus`, `\lVert`…), big operators with limits (`\bigcup`,
  `\bigoplus`, `\coprod`…), algebra and group theory (`\rtimes`,
  `\trianglelefteq`, `\Hom`…) and category theory (`\hookrightarrow`,
  `\dashv`, `\colon`…).
- Combinatorics notation: the infix `\choose`, `\brack`, `\brace`,
  `\over` and `\atop`, plus `\tbinom`, `\dbinom`, `\multiset`,
  `\underline`, `\nmid` and `\#`.
- Physics notation: `\dd`, `\dv`, `\pdv`, `\abs`, `\norm`, `\order`,
  `\vb`, `\vu`, `\curl` and `\dddot`; quantum notation: `\bra`, `\ket`,
  `\braket`, `\ketbra`, `\expval`, `\mel`, `\comm`, `\acomm`, `\dag` and
  `\Tr`.
- Build-time themes: every colour is a constant in `src/theme.rs`; edit
  it and rebuild to restyle draw.
- Text from other apps: `Ctrl+V` in an open text block or shape text
  inserts the system clipboard's text at the caret.
- Grids from text: `Ctrl+T` turns the one selected text block into a grid
  (lines are rows, whitespace separates cells), and `Ctrl+Shift+V` builds
  one from the clipboard at the cursor.
- The arrow keys add or remove columns and rows of the one selected grid
  under the Select tool, keeping its contents.
- Zero-based numbering: `Ctrl+N` switches the first number between 1 and 0
  and restarts the counter.
- Graphs from text: `Ctrl+L` turns the one selected text block of edges
  into a layered tree or a circle graph, in one undo step.
- Coordinate planes from text: `Ctrl+P` turns the one selected text block
  of `x y` lines into axes, numbered ticks and filled points.
- Labels on plotted points: anything after a point's two numbers, such as
  `2 3 $C$`, is written just up and to the right of it.
- Graph input as pasted: a first line `graph:`, `tree:`, `dgraph:`,
  `parents:` or `parents0:` says how `Ctrl+L` reads the lines below it,
  so a problem's input needs no `>` and its count line is skipped.
- Spaces around edge separators: `1 > 3` and `1 - 3` read as `1>3` and
  `1-3`.
- Formulas in graphs: `$…$` node names and weights, such as
  `$s$ $t$ $\infty$`, are typeset inside the circles and beside the
  edges.
- Spacing in formulas: `\:`, `\;`, `\!`, `\quad`, `\qquad`, `\ ` and `~`.
- Labelled arrows in formulas: `\xrightarrow`, `\xleftarrow`,
  `\xleftrightarrow`, `\xRightarrow`, `\xLeftarrow`, `\xLeftrightarrow`,
  `\xmapsto` and `\xhookrightarrow` stretch to fit a label above and an
  optional `[label]` below.
- Stacking order: `Ctrl+]` / `Ctrl+[` raise or lower the selection past
  the nearest overlapping shape, `Ctrl+Shift+]` / `Ctrl+Shift+[` send it to
  the top or bottom.
- Align and arrange: `Alt+←/→/↑/↓` align the selection's edges, and
  `Alt+H` / `Alt+V` lay it out as a compact row or column without
  overlap.
- Weighted graph input: a weight after a pair (`1>3 7`, `1-2 $w$`), `0`
  as the root in `parents:`, and the `wtree:`, `wgraph:` and `wdgraph:`
  keywords.
- Segment trees: `segtree: 8` and `Ctrl+L` draw the tree of ranges
  `[1, 8]`, `[1, 4]`, … as squares, each with an empty box under it for
  the node's value (from `[0, 7]` after `Ctrl+N`).
- Dragging the bucket across a grid fills every cell it crosses, in one
  undo step; `Esc` cancels.
- `\left` and `\right` in formulas draw brackets that grow to fit their
  content.
- `matrix`, `pmatrix`, `bmatrix`, `vmatrix` and `cases` environments in
  formulas.
- Resize handles on the corners of a selection under the Select tool, and
  `Alt+]` / `Alt+[` to grow or shrink it by 10 %.
- `Ctrl+E` exports the view to `~/draw-<date>-<time>.png`.
- Autosave for crashes: `draw --recover` brings back the last autosave and
  `draw --recover prev` the one before.
- Display formulas: `$$…$$` is a formula on its own centred line, with
  operator limits above and below and full-size fraction parts;
  `\dfrac` and `\tfrac` pick the size by hand.
- Laser pointer: hold `Q` and move the pen or mouse; a red trail follows
  it and fades within a second. Nothing is drawn.
- Lock shapes: `Ctrl+K` locks the selection so a background table or
  diagram can no longer be selected, moved or erased (it still takes
  fills and text); `Ctrl+Shift+K` unlocks everything.
- Shape recognition: `Z` right after a pen stroke turns a shaky line,
  box or circle into a line, rectangle or ellipse; `Ctrl+Z` gives the
  stroke back.
- Minimap: while you pan, a corner map shows the whole drawing and where
  you are; hold `Space` and click or drag in it to jump.
- Command palette: `Ctrl+Shift+P` lists the commands with their keys;
  type to filter, `Enter` runs one, `Esc` closes it.

### Changed

- Native Wayland is the default on Wayland sessions; the .deb and .rpm
  recommend the Wayland libraries.
- Building from source needs Rust 1.99 or newer.
- Text in rectangles, ellipses and grid cells is always on, and
  `DRAW_EXPERIMENTAL` is gone. A numbered rectangle or ellipse holds no
  text: typing there makes a free text block, and numbering a shape
  that already holds text leaves it unnumbered.

### Deprecated

- The X11 backend (XWayland on Wayland sessions and plain X11 sessions),
  removed in 2.0.0; `DRAW_BACKEND=x11` prints a notice.

### Fixed

- Long sessions no longer run out of memory: undo history is capped at
  64 MiB, so moving a large selection again and again cannot grow
  memory until the system kills draw.
- `Ctrl-C` in the terminal and `SIGTERM` close the window in order and
  note it in the diagnostics log; a second `Ctrl-C` quits at once. A
  crash signal (segfault, abort) saves a diagnostics dump first.
- A pen line drawn in one movement stays one stroke (and one undo step)
  when the tablet briefly reports the tip lifting mid-line.
- On the native Wayland backend (experimental), each key press is typed
  once: a letter could show up three times when the compositor
  re-announced the keyboard.
- The text size remembered for new blocks stays on the size ladder,
  whatever the zoom was when the edit ended: zooming far in during an
  edit no longer makes the next block huge, or leaves a snapshot that
  draw cannot load.
- On the native Wayland backend, draw no longer crashes when a keyboard
  arrives without a usable keymap: the last good keymap stays.
- While a block with a formula is edited, no second outline ends in the
  middle of its source text.

## [1.4.3] - 2026-10-22

### Fixed

- The upper limit of an integral in a formula (`$\int_0^\pi$`) sits right
  beside the top of the sign instead of half a letter width away.

## [1.4.2] - 2026-10-22

### Fixed

- Pen pressure works on the native Wayland backend
  (`DRAW_BACKEND=wayland`): strokes no longer keep a constant width on
  compositors that also send the pen as mouse input, such as Hyprland.
  The mouse is ignored there while the pen hovers over the window.

## [1.4.1] - 2026-10-22

### Fixed

- Holding a pen's barrel button and touching the tablet pans or erases
  again instead of drawing, on tablets that report the tip just before the
  button (such as the HUION 420).

## [1.4.0] - 2026-10-21

### Added

- Integrals in formulas: `\int`, `\iint`, `\iiint`, `\oint` and `\oiint`
  are drawn large like `\sum`, with their limits beside the sign
  (`$\int_0^1 f(x)\,dx$`), and `\,` is a thin space.
- The symbols most used in physics: `\partial \nabla \hbar \ell \Re \Im
  \AA \degree`, `\forall \exists \emptyset \prime`, `\vdots \ddots \vert
  \Vert`, relations such as `\propto \sim \simeq \cong \ll \gg \perp
  \mid`, arrows such as `\rightarrow \leftrightarrow \mapsto
  \rightleftharpoons`, operators such as `\mp \otimes \circ \dagger`, and
  `\langle \rangle`.
- New text blocks start at the size of the last block resized with
  `Ctrl+]` / `Ctrl+[`, so a bigger font no longer has to be set again for
  every block; `[` / `]` go back to sizing text by the stroke width.
- Accents in formulas: `\vec`, `\hat`, `\tilde`, `\dot`, `\ddot`, `\bar`
  and `\overline` sit centred over their letter or group, leaning with
  italic letters (`$\vec{F} = m\ddot{x}$`, `$\hat{n}$`, `$\overline{AB}$`).

### Changed

- Pen, line and smart snap moved to the left hand, so they can be picked
  while the right hand holds the mouse or the pen: pen `P` → `D`, line
  `L` → `W`, smart snap `M` → `X`. `P`, `L` and `M` no longer do anything.
  The toolbar shows the new keys.

## [1.3.0] - 2026-10-20

### Added

- Pen pressure: with the Pen tool, pressing harder draws a thicker line. A
  normal (half) press gives the width chosen with `[` / `]`, a light touch
  down to a quarter of it and a hard press up to twice, and the width
  changes along the stroke. Works on the X11 and native Wayland backends.
  Mouse strokes and the other tools are unchanged.
- Pen tablets on the experimental native Wayland backend
  (`DRAW_BACKEND=wayland`): the pen now draws, and both barrel buttons
  work (middle = pan, right = erase).

### Changed

- draw now builds against a patched copy of its window library, miniquad
  0.4.11, in `vendor/miniquad` (pen tablet input; changes listed in
  `vendor/miniquad/PATCHED.md`). No new runtime libraries are needed.

### Fixed

- On the native Wayland backend the second barrel button of a pen, which
  Xwayland drops, now reaches draw (as the right button, erasing).

## [1.2.0] - 2026-10-20

### Added

- Pen tablets: with a tablet attached, draw switches to pen mode (shown as
  **pen** in the toolbar) and treats a tap that slips less than 16 px as a
  clean click, so pen taps select, place text and no longer draw tiny
  shapes. `DRAW_TABLET=off` / `on` overrides the detection.

## [1.1.1] - 2026-10-15

### Fixed

- Zoom on the experimental native Wayland backend (`DRAW_BACKEND=wayland`)
  was several times faster per wheel notch than on X11; one notch now
  zooms the same step on both.

## [1.1.0] - 2026-10-15

### Added

- Text blocks: the Text tool (`T`) places free-standing text with Greek
  letters and math symbols in an embedded monospaced font. No shortcut
  fires while typing; `Esc` finishes, `Ctrl+Z` cancels the edit, `Ctrl+[` /
  `Ctrl+]` resize the block. Blocks move, copy, erase, snap and undo like
  other shapes; edit one again with a Text click or a Select double-click.
- TeX formulas in text blocks: `$…$` is typeset once the block is
  finished — superscripts and subscripts, `\frac`, `\sqrt`, `\binom`,
  `\sum` / `\prod` / `\min` / `\max` / `\lim` with limits, Greek letters,
  relations, operators, brackets and `\text{…}`. The source shows while
  editing; anything outside the subset is drawn as typed in red.
  Formulas are set in Latin Modern Math, the LaTeX font — italic
  variables, upright operators and functions, TeX's spacing — and
  `\mathcal{…}` gives calligraphic capitals.
- Text in rectangles, ellipses and grid cells (experimental, off unless
  `DRAW_EXPERIMENTAL=shape-text`): click inside a shape or cell with the
  Text tool, or click a selected shape again, to type into it; `Tab` /
  `Enter` walk grid cells. Text shrinks to fit, hides the shape's number,
  moves and copies with the shape, and the fill eraser clears it.
- Linux packages: `scripts/package.sh` builds a portable tarball (with
  `install.sh`), a `.deb`, an `.rpm` and a Flatpak bundle that run on
  glibc 2.28 and newer (Debian 10+, Ubuntu 20.04+, RHEL 8+), with a
  desktop entry, icon and metainfo, and declare the X11 and OpenGL
  libraries draw needs.
- A missing display or library prints one line naming what to install
  and exits, instead of panicking; `DRAW_SKIP_PREFLIGHT=1` skips the
  check.
- A crash writes a report with the app version and build id to stderr
  and to `~/.local/state/draw/crash.log`; release packages ship split
  debug symbols (`draw.debug`) to trace it.
- Experimental native Wayland: `DRAW_BACKEND=wayland` runs draw without
  XWayland (falls back to X11 if Wayland is unavailable). X11 stays the
  default; the Flatpak grants both sockets.

### Changed

- Number labels use the embedded monospaced font.
- Text redraws much faster: a canvas full of text blocks no longer
  hitches for a tenth of a second after zooming to a new text size, and
  every redraw of 500 blocks stays within a 60 Hz frame.

## [1.0.0] - 2026-10-04

First release.

### Added

- Infinite canvas: pan with middle drag or `Space`+drag, zoom at the cursor
  with the wheel (0.05× – 20×), fit everything with `F`, reset with `0`.
- Drawing tools: smoothed pen, line, arrow, rectangle, ellipse; `Shift`
  constrains to squares, circles and 45° angles.
- Grid tool: drag out a table and size it live with the arrow keys (up to
  64 × 64), with optional row and column indices.
- Auto-numbering: new circles, boxes and grid indices are numbered while
  numbering is on; `Shift+N` restarts at 1.
- Bucket fill for shapes and single grid cells; the eraser clears fills or
  whole objects.
- Snapping: alignment guides, outline snapping (arrows meet circles at their
  edge) and an optional snap grid; `Alt` disables snapping while drawing.
- Editing: select, move, `Alt`-drag to duplicate, copy, cut, paste,
  duplicate, select all, delete and clear canvas.
- Unlimited undo and redo of every edit, including clearing the canvas.
- Anti-tremor stroke smoothing with four levels (off, low, medium, high).
- 4× MSAA anti-aliasing (`DRAW_MSAA` to change it).
- Toolbar with clickable tools, colours and helpers, hidden with `Tab`.
- Kanagawa Dragon dark theme with a fixed six-colour palette.
- Keyboard shortcut for every tool and action.
- Idle-friendly event loop (≈ 0 % CPU while idle), layered redraws and
  frame reuse during pan and zoom, smooth with thousands of shapes on an
  8th-gen i5 iGPU (`DRAW_FRAME_TIMES=1` logs frame times).

[Unreleased]: https://github.com/UmBender/draw/compare/v2.0.2...HEAD
[2.0.2]: https://github.com/UmBender/draw/compare/v2.0.1...v2.0.2
[2.0.1]: https://github.com/UmBender/draw/compare/v2.0.0...v2.0.1
[2.0.0]: https://github.com/UmBender/draw/compare/v1.6.0...v2.0.0
[1.6.0]: https://github.com/UmBender/draw/compare/v1.5.0...v1.6.0
[1.5.0]: https://github.com/UmBender/draw/compare/v1.4.3...v1.5.0
[1.4.3]: https://github.com/UmBender/draw/compare/v1.4.2...v1.4.3
[1.4.2]: https://github.com/UmBender/draw/compare/v1.4.1...v1.4.2
[1.4.1]: https://github.com/UmBender/draw/compare/v1.4.0...v1.4.1
[1.4.0]: https://github.com/UmBender/draw/compare/v1.3.0...v1.4.0
[1.3.0]: https://github.com/UmBender/draw/compare/v1.2.0...v1.3.0
[1.2.0]: https://github.com/UmBender/draw/compare/v1.1.1...v1.2.0
[1.1.1]: https://github.com/UmBender/draw/compare/v1.1.0...v1.1.1
[1.1.0]: https://github.com/UmBender/draw/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/UmBender/draw/releases/tag/v1.0.0
