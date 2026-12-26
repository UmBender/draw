---
title: Text blocks
task: "[[T29 Text blocks]]"
adrs: ["[[ADR-T29-1 Text shape with monospaced layout and an embedded font]]", "[[ADR-T29-2 Text edit mode]]", "[[ADR-T29-3 Resize text while typing]]", "[[ADR-T37-1 Remember the last text size]]", "[[ADR-T83-1 Paste text through an input event]]", "[[ADR-T221-1 Inline styles as markup in the text]]", "[[ADR-T224-1 Fenced code blocks in text blocks]]", "[[ADR-T278-1 The selection of an open text is a fixed end beside the caret]]", "[[ADR-T279-1 Text copied from an open text leaves as a clipboard effect]]", "[[ADR-T280-1 An open text has its own undo steps]]", "[[ADR-T281-1 The shell counts clicks and the gesture keeps what they select]]", "[[ADR-T282-1 The shell grabs an end of the text selection]]"]
tutorial: "[[29 Typing on a canvas without losing the shortcuts]]"
shortcuts: ["T", "Esc", "Ctrl+Enter", "Enter", "Tab", "Ctrl+Z", "Ctrl+[", "Ctrl+]", "Ctrl+V", "Ctrl+A", "Ctrl+C", "Ctrl+X"]
tags: [feature]
---

# Text blocks

## What it does

Write notes straight on the canvas: a complexity, a recurrence, `n ≤ 2·10⁵`,
`dp[i][j]`, Greek letters and math symbols. Click with the Text tool and
type; the block zooms with the canvas, stays sharp at every zoom, and moves,
copies, erases, snaps and undoes like any other shape. While you type no
shortcut fires — `D` is a `d`, `1` is a `1` — and one `Esc` gives the keys
back.

## How to use

| Action | Shortcut / gesture |
|--------|--------------------|
| Text tool | `T` or the toolbar |
| New block | Text tool, click where the top-left corner goes |
| Finish the block | `Esc`, `Ctrl+Enter`, or click elsewhere (with the Text tool that click starts the next block) |
| New line | `Enter` |
| Indent | `Tab` (four spaces) |
| Move the caret | `←` `→` `↑` `↓`, `Home`, `End`, or click inside the block |
| Move by word / to the ends of the text | `Ctrl+←` `Ctrl+→` / `Ctrl+Home` `Ctrl+End` |
| Select | `Shift` with any of those moves, drag inside the block, or `Shift` + click |
| Select all the text | `Ctrl+A` |
| Select a word / a line | double / triple click; keep the last one held and drag to take more |
| Select by touch (tablet) | drag over the open text or double tap a word, then drag the handles at its ends; the bar has **Cut**, **Copy**, **Paste** and **Select all** |
| Delete | `Backspace`, `Delete` |
| Delete a word | `Ctrl+Backspace`, `Ctrl+Delete` |
| Copy / cut the selected text | `Ctrl+C` / `Ctrl+X` |
| Paste text, also from another app | `Ctrl+V` while the block or shape text is open |
| Undo / redo while typing | `Ctrl+Z` / `Ctrl+Shift+Z` or `Ctrl+Y`; on a tablet, the dock or a two / three finger tap |
| Edit a block again | Text tool: click it |
| Select a block (to move, resize or convert it) | Select tool: one click on it shows its handles at once |
| Text size | `[` / `]` before clicking (the stroke width ladder: 14–76 px) |
| Bigger / smaller while typing | `Ctrl+]` / `Ctrl+[` (one step of the same ladder) |
| Keep that size for the next blocks | automatic after `Ctrl+]` / `Ctrl+[`; `[` / `]` go back to the width size |
| Text colour | `1`–`6` before clicking |

Finishing an edit is one undo step: `Ctrl+Z` afterwards removes the new
block or restores the old text. A block left empty (or only spaces)
disappears. Once you resize a block with `Ctrl+]` / `Ctrl+[` and finish
it, new blocks start at its on-screen size until you press `[` or `]`
([[T37 Remember the text size]]). With grid or smart snap on, the clicked corner snaps like the
start of a shape, and other shapes snap to a block's edges and centre.

## How it works

`Shape::Text { origin, text, size, style }` lives in the document
(`src/core/shape.rs`). Its layout is a monospaced grid computed in
`src/core/text_layout.rs` — every character is 0.6 × 1.25 em — so bounds,
hit-testing, caret placement and snapping are pure, tested and fuzzed
([[ADR-T29-1 Text shape with monospaced layout and an embedded font]]).
The block being typed is a `TextEdit` in `src/core/tools/text.rs`, outside
the document until it is committed; the editor sends it typed characters
(`InputEvent::Char`) and editing keys and keeps every key away from the
keymap ([[ADR-T29-2 Text edit mode]]). The shell draws each glyph at its
cell from an embedded 124 KB subset of Adwaita Mono, rasterized near its
on-screen size once into its own glyph atlas (`src/shell/glyphs.rs`) and
drawn as textured quads in the same batched meshes as the shapes
(`src/shell/render.rs`); the number labels and grid indices use the same
font and path ([[ADR-T32-1 Own glyph atlas rasterized with fontdue]],
[[ADR-T32-2 Shapes and glyphs share one textured batch]]).
The remembered size is `text::State::size_px`, in on-screen pixels so it
survives a zoom; `State::new_size_px` gives it or the width rule
([[ADR-T37-1 Remember the last text size]]).
`Ctrl+V` in an open edit makes the shell read the system clipboard and send
`InputEvent::Paste`; `text::clean_paste` keeps line breaks, drops control
characters, turns a tab into four spaces and stops at 64 KiB. Pasted text
is part of the edit, so `Ctrl+Z` during it takes the whole paste back. Outside an edit
`Ctrl+V` still pastes shapes
([[ADR-T83-1 Paste text through an input event]]).
While typing, only the overlay is redrawn and the caret does not blink, so
the app stays idle between keys.

## Selecting

A selection is what lies between the caret and a second, fixed end; when they
meet there is none
([[ADR-T278-1 The selection of an open text is a fixed end beside the caret]]).
Typing, `Enter`, `Tab` and `Ctrl+V` replace it; `Backspace` and `Delete` remove
it. `←` / `→` without `Shift` go to its start / end, and a click without
`Shift` clears it. A word is a run of letters, digits and `_`, accented and
Greek letters included. In a grid cell `Tab` and `Enter` still change cell.
The drag works with the Text tool and with the Select tool on an open text, and
goes on when it leaves the block; the drag of the click that opens a text does
not select. The selection is a band behind the glyphs, with half a cell for a
selected line break.

A double click selects the word under the pointer, a triple click its line
without the line break, and a fourth click starts again. On spaces or symbols a
double click takes that run of them. Holding the last click and dragging takes
whole words or lines, in both directions, and keeps the first one selected.
`Shift` + click extends to the click, whatever the count. A double click with
the Text tool on a closed block, shape or cell opens it and selects the word of
the source, which can differ from the typeset word seen before. Clicks count
together within 400 ms and 8 px; a pen or a finger has 12 dp, as its taps do.
The shell counts the clicks with its clock (`src/shell/clicks.rs`) and tells the
core with `Editor::set_clicks`
([[ADR-T281-1 The shell counts clicks and the gesture keeps what they select]]).

`Ctrl+C` and `Ctrl+X` put the selected source on the system clipboard, as
typed; with nothing selected they do nothing. The core has no clipboard, so
`Editor` queues the text as `Effect::Clipboard` and the shell writes it right
after that key, so a `Ctrl+V` in the same frame reads it. The copied shapes are
not touched. On Android the shell remembers the stamp of that clip, so that
*Paste* gives the text and not shapes copied before it
([[ADR-T279-1 Text copied from an open text leaves as a clipboard effect]]).
Only plain text is copied.

The tablet interface adds a handle at each end of the selection and a bar with
its commands ([[Touch interface]]); the desktop draws neither. The shell places
them (`src/shell/text_selection.rs`) and asks the core for one thing,
`Editor::grab_text_end`: the caret goes to the end that is held, and the rest is
a drag that selects by characters, so passing the other end swaps them
([[ADR-T282-1 The shell grabs an end of the text selection]]).

## Undo while typing

An open text has its own undo steps; `Ctrl+Z` never closes it and never
reaches the history of the document
([[ADR-T280-1 An open text has its own undo steps]]). Characters typed in a
row are one step, which ends at a space, a line break or a move of the caret;
so are `Backspace` in a row and `Delete` in a row. A paste, a cut, a removed
selection or word and a size change are one step each. Undo gives back the
caret and the selection of that moment. To throw an edit away, take back every
step and press `Esc`. Once the text is finished, the whole edit is one undo
step of the document.

## Markup

The text is stored as written. The finished block shows Markdown inline
styles ([[T221 Bold, italic, code and strikethrough in text blocks]]) and
fenced code blocks ([[T224 Fenced code blocks in text blocks]]); edit mode
shows the source. `text_layout::typeset` turns a fenced block into `Code`
runs taken as written, with `InlineRun::lang` holding the info string, and
one `Decoration::CodeBand` over all its content lines
([[ADR-T224-1 Fenced code blocks in text blocks]]).

## Limits

- The remembered size lasts for the session only.
- The handles and the bar of a selection are only in the tablet interface, and
  there is no magnifier under the finger.
- A double click selects only in a text, with the Text tool or in an open one.
- The undo steps of an open text end when it is finished, and hold at most
  4 MiB; the oldest go first.
- After a restart of the Android app, *Paste* with no text open may give the
  shapes copied before a text that was copied from a block.
- One monospaced font family; no word wrap, alignment or font choice.
- Code blocks have no syntax highlighting and no indented form.
- No IME composition (dead keys work through the keyboard layout).
- `Ctrl+V` reads only `UTF8_STRING` text, and waits for the app that owns
  the clipboard; each paste holds at most 64 KiB.
- Characters outside the font's Latin, Greek and math ranges show a
  replacement box; wide (CJK) characters overlap their neighbour.
- Text inside rectangles and grid cells is
  [[T31 Text in rectangles and grid cells]]; formulas are
  [[T30 Basic TeX formulas]].
