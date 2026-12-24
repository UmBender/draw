# draw

A minimal, fast, keyboard-first scratch canvas for competitive programming.

Sketch a graph, a DP table or a geometry case while you think, then throw it
away. There are no files to manage, nothing needs configuring, and every
action has a single-key shortcut so your hands never leave the keyboard for
long. If it crashes, `draw --recover` brings your drawing back.

- **Never breaks during a contest** — few dependencies (`fontdue`, `png`,
  `ttf-parser`), isolated `unsafe` only in `draw-sys`/`draw-gfx`, fuzzed core.
- **Fast on weak hardware** — sleeps until you touch it (≈ 0 % CPU idle),
  redraws only what changed, stays smooth with thousands of shapes on an
  8th-gen i5 iGPU.
- **Keyboard first** — every tool and action has a shortcut.
- **Shaky-hand friendly** — strokes are smoothed and simplified as you draw.

## Features

- **Infinite canvas** — pan with middle drag or `Space`+drag, zoom at the
  cursor with the wheel (0.05× – 20×), fit everything with `F`. While you
  pan, a minimap in the corner shows the whole drawing and where you are;
  hold `Space` and click in it to jump.
- **Laser pointer** — hold `Q` and move the pen or mouse: a red trail
  follows it and fades within a second, and nothing is drawn.
- **Drawing tools** — smoothed pen, line, arrow, rectangle, ellipse; `Shift`
  constrains to squares, circles and 45° angles.
- **Grid tool** — drag out a table, size it live with the arrow keys
  (up to 64 × 64), with optional row and column indices. Select a finished
  table and the arrows add or remove its columns and rows.
- **Numbered nodes** — with numbering on, every new circle or box gets the
  next number: graphs in seconds.
- **Text blocks** — click and type notes with Greek letters and math
  symbols (`O(n log n)`, `α ≤ β`); no shortcut fires while you type, `Esc`
  finishes.
- **Text in shapes** — type inside a rectangle, a circle or a grid cell
  (a DP table, named graph nodes); text shrinks to fit and moves with the
  shape. A numbered node keeps its number instead.
- **Formulas** — `$…$` in a text block is typeset TeX: scripts, fractions,
  roots, sums with limits (`$\sum_{k=1}^{n} k^2$`).
- **Fill** — bucket fills a shape or a grid cell, and a drag fills every
  cell it crosses; the eraser clears fills or whole objects.
- **Snapping** — smart snap to alignment guides and shape outlines (arrows
  meet circles at their edge), plus an optional snap grid.
- **Editing** — select, move, resize by the corner handles or with
  `Alt+[` / `Alt+]`, `Alt`-drag to duplicate, copy / cut / paste, select
  all, delete, clear canvas, raise / lower with `Ctrl+]` / `Ctrl+[`
  (`Shift` for top / bottom), align edges with `Alt+←/→/↑/↓`, lay out
  as a row / column without overlap with `Alt+H` / `Alt+V`.
- **Lock shapes** — `Ctrl+K` locks the selection so a background table or
  diagram can no longer be selected, moved or erased; it still takes fills
  and text. `Ctrl+Shift+K` unlocks everything.
- **Shape recognition** — keep still at the end of a pen stroke, or press
  `Z` right after it, to turn a hurried
  line, box or circle (rounded corners, an overshoot, a tail are fine) into
  a clean line, rectangle or ellipse; `Ctrl+Z` gives the stroke back.
- **Scribble to erase** — with the pen, scribble back and forth over a
  drawing and lift: both go, and `Ctrl+Z` brings the drawing back.
- **Six pages** — `Alt+1`…`Alt+6` switch canvases (one per problem); each
  keeps its own shapes, view and undo history. A switcher under the undo
  and redo buttons, one per row like the colours, shows 1–6 (current page
  filled, pages with a drawing marked, empty ones dimmed); click one to go
  there. It needs a window about 1000 px tall to show whole.
- **Unlimited undo / redo** of every edit, including clearing the canvas.
- **Anti-tremor** — four smoothing levels (off, low, medium, high).
- **Anti-aliasing** — 4× MSAA by default.
- **Toolbar** — clickable tools, colours and helpers, hidden with `Tab`.
- **Pen tablets** — draw with a pen; pressure sets the stroke width, and
  taps are clean clicks while a tablet is attached.
- **Kanagawa Dragon** dark theme with a fixed six-colour palette.

## Next steps

- [Install](install.md) — packages, NixOS, AUR, COPR, Flatpak, or build from source.
- [Quick Start](quick-start.md) — draw your first graph and DP table in a minute.
- [Shortcuts](shortcuts.md) — full keyboard and gesture reference.
