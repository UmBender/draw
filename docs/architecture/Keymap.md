---
tags: [architecture]
task: "[[T11 Keymap and macros]]"
status: implemented
---

# Keymap

Bindings implemented by [[T11 Keymap and macros]] (`src/core/keymap.rs`); modifiers
match exactly ([[ADR-T11-1 Exact modifier matching]]). Pen, line and smart
snap sit under the left hand ([[ADR-T38-1 Left-hand keys for pen, line and smart snap]]). Changes require an ADR.

## Tools (single key, no modifier)

| Key | Tool |
|-----|------|
| `D` | Pen (freehand, smoothed) |
| `W` | Line |
| `A` | Arrow |
| `R` | Rectangle |
| `C` | Circle / ellipse |
| `E` | Eraser (removes whole objects; pressed on a fill, clears fills instead — [[ADR-T21-2 Eraser mode chosen on press]]) |
| `B` | Bucket (fills the clicked rectangle/ellipse or grid cell; a drag fills every cell of that grid it crosses — [[ADR-T88-1 Bucket drag previews cells and commits on release]]) |
| `V` | Select / move |
| `H` | Hand (pan) |
| `G` | Grid (table of cells) |
| `T` | Text blocks ([[T29 Text blocks]]) |

## Style

| Key | Action |
|-----|--------|
| `1`–`6` | Pick colour from the palette |
| `[` / `]` | Thinner / thicker stroke |
| `S` | Cycle anti-tremor strength (off → low → medium → high) |

## Edit

| Key | Action |
|-----|--------|
| `Ctrl+Z` | Undo |
| `Ctrl+Shift+Z`, `Ctrl+Y` | Redo |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste at cursor |
| `Ctrl+D` | Duplicate selection (macro: copy + paste with offset) |
| `Ctrl+A` | Select all |
| `Ctrl+T` | Replace the only selected text block by a grid of its lines and words ([[ADR-T84-1 Grid from text keys and table rules]]) |
| `Ctrl+Shift+V` | Build a grid from the system clipboard at the cursor; read by the shell, not in the keymap table ([[ADR-T84-1 Grid from text keys and table rules]]) |
| `Ctrl+L` | Replace the only selected text block by the graph or tree of its edges ([[ADR-T87-1 Graph from an edge list key and layout rules]]) |
| `Alt+]` / `Alt+[` | Grow / shrink the selection by 10 % about its centre ([[ADR-T91-1 Resize handles and scale rules]]) |
| `Ctrl+P` | Replace the only selected text block by a coordinate plane of its `x y` points ([[ADR-T93-1 Coordinate plane key and plotting rules]]) |
| `Ctrl+]` / `Ctrl+[` | Raise / lower the selection one step, past the nearest shape that overlaps it ([[ADR-T100-1 Z-order keys and restack transactions]]); in text edit mode they resize text instead |
| `Ctrl+Shift+]` / `Ctrl+Shift+[` | Selection to the top / bottom of the stacking order |
| `Alt+←` / `Alt+→` / `Alt+↑` / `Alt+↓` | Align the selected shapes' left / right / top / bottom edges to that side of the selection's box ([[ADR-T101-1 Align and distribute keys]]); in text edit mode they move the caret |
| `Alt+H` / `Alt+V` | Space three or more selected shapes with equal horizontal / vertical gaps, the outer two fixed |
| `Z` | Replace the last pen stroke, if nothing else was done since, by the line, rectangle or ellipse it looks like; a stroke that fits none stays ([[ADR-T109-1 Shape recognition on Z]]); in text edit mode it types `z` |
| `Delete`, `Backspace` | Delete selection |
| `Ctrl+Backspace` | Clear canvas (undoable); locked shapes stay |
| `Ctrl+K` | Lock the selected shapes and clear the selection: they can no longer be selected, moved or erased, but still take fills and text ([[ADR-T107-2 Ctrl+K locks and Ctrl+Shift+K unlocks]]) |
| `Ctrl+Shift+K` | Unlock every shape |
| `Esc` | Cancel current gesture / clear selection |

## View

| Input | Action |
|-------|--------|
| Mouse wheel | Zoom towards cursor |
| Middle drag, `Space` + drag | Pan (from any tool) |
| `0` | Reset view (origin, zoom 1) |
| `F` | Fit view to all content |
| `Tab` | Show / hide toolbar |
| `Ctrl+E` | Export the view to a PNG file in the home directory ([[ADR-T92-2 Ctrl+E reads back the document layer]]); ignored during a text edit or a gesture |

## Helpers

Added by [[T16 Shape model v2 and helper skeleton]]
([[ADR-T16-2 Helper key bindings]]). None of these cancels a gesture.

| Key | Action |
|-----|--------|
| `X` | Smart snap on / off |
| `Shift+G` | Grid snap on / off |
| `N` | Auto-numbering on / off (circles and squares get numbers, new grids get axis indices — [[ADR-T22-1 Numbering toggle drives grid indices]]) |
| `Shift+N` | Restart numbering at the first number |
| `Ctrl+N` | First number 1 / 0, restarts the counter ([[ADR-T86-1 Zero-based numbering switch]]) |
| `→` / `←` | Grid: one more / one less column (1–64, live while dragging); with the Select tool and one grid selected, of that grid ([[ADR-T85-1 Arrows resize the one selected grid]]) |
| `↓` / `↑` | Grid: one more / one less row (1–64, live while dragging); with the Select tool and one grid selected, of that grid |

## Text edit mode

Added by [[T29 Text blocks]] ([[ADR-T29-2 Text edit mode]]). While a text
block is open **no binding above fires**: every key types its character
(from the keyboard layout), and only these keys act.

| Key | Action |
|-----|--------|
| `Esc`, `Ctrl+Enter` | Commit the block (one undo step) and leave |
| `Ctrl+Z` | Take back the last change of the text ([[ADR-T280-1 An open text has its own undo steps]]) |
| `Ctrl+Shift+Z`, `Ctrl+Y` | Bring it back |
| `Enter` | New line |
| `Tab` | Four spaces |
| `←` / `→` | Previous / next character |
| `↑` / `↓` | Previous / next line, same column |
| `Home` / `End` | Start / end of the line |
| `Ctrl+←` / `Ctrl+→` | Previous / next word |
| `Ctrl+Home` / `Ctrl+End` | Start / end of the text |
| `Shift` + any of those moves | Select ([[ADR-T278-1 The selection of an open text is a fixed end beside the caret]]) |
| `Ctrl+A` | Select all the text |
| `Backspace` / `Delete` | Delete the selection, or the character before / after the caret |
| `Ctrl+Backspace` / `Ctrl+Delete` | Delete the selection, or the word before / after the caret |
| `Ctrl+]` / `Ctrl+[` | Bigger / smaller text, one step of the 14–76 px ladder ([[ADR-T29-3 Resize text while typing]]) |
| `Ctrl+C` / `Ctrl+X` | Copy / cut the selected text to the system clipboard; nothing without a selection ([[ADR-T279-1 Text copied from an open text leaves as a clipboard effect]]) |
| `Ctrl+V` | Paste text from the system clipboard at the caret, replacing the selection ([[ADR-T83-1 Paste text through an input event]]) |

A press outside the block (that does not pan) commits it too; toolbar
buttons commit it before acting, except Undo, which takes back its last
change.

## Gesture macros

| Gesture | Action |
|---------|--------|
| `Shift` while drawing | Constrain: square/circle, 45° lines and arrows |
| Right drag | Temporary eraser, from any tool |
| `Alt` + drag selection | Duplicate while moving |
| Drag a corner handle (Select) | Resize the selection about the opposite corner; `Shift` keeps the proportions |
