---
id: ADR-T225-1
title: Markdown containers to shapes
status: accepted
kind: decision
date: 2026-12-20
task: T225
builds_on: ["[[ADR-0014 Minimal dependencies and no unsafe]]"]
amends: ["[[ADR-T222-1 Markdown blocks to shapes]]"]
supersedes: []
reverts: []
superseded_by:
tags: [adr, core, markdown]
---

# ADR-T225-1 Markdown containers to shapes

## Context

[[ADR-T222-1 Markdown blocks to shapes]] leaves blockquotes, lists, tables,
links and images flat. T225 lays them out. Two points of the owner's mapping
table cannot be done as written: the embedded monospace font has no `☐` `☑`
(its subset has no U+2600 block, and the fonts are not T225's to change), and
the palette has no muted or grey colour (a text block has one colour).

## Decision

`INDENT` is two cells of body text: `2 * ADVANCE * BODY_SIZE_PX`.

1. **Task boxes** are `□` (open) and `■` (done), from the block the font has.
   They replace the bullet; an ordered task item keeps its number.
2. **Link targets** are written as a code span, `` text (`url`) ``: the tinted
   band sets the URL apart, and a code span keeps `_` and `*` literal. A
   backtick in a URL is written `%60`. No new colour.
3. **Autolinks** (`<scheme:…>`, `<user@host>`) become `` `url` `` once.
4. **Reference links** (`[t][r]`, `[t][]`, `[t]`) use every definition of the
   document, matched without case and with whitespace runs as one space; the
   first one wins. Without a definition the source stays as written. A link
   title is dropped; an empty target leaves the text alone; empty text leaves
   the code span alone.
5. **Blockquote**: a vertical `Line` (ink, width 2) at the current left edge,
   from the top of the quote to the bottom of its last shape; the inner blocks
   start `INDENT` to the right. A quote that draws nothing has no line.
6. **Thematic break inside a quote or a list item** draws the rule at the
   current left edge and never starts a page, so no quote line spans pages.
7. **Lists** are one text block of one line per paragraph, two spaces per
   nesting level. Bullets are `•`, `◦`, `▪` for 0, 1 and 2 or more enclosing
   lists. Lines after an item's first (hard breaks, further paragraphs) are
   indented to the column after the marker. Code, quotes, tables, rules and
   images inside an item end the text block, are drawn as their own shapes
   `INDENT * (level + 1)` to the right of the list, and the list goes on in a
   new text block with the same left edge.
8. **Images**: the text keeps the alt in place and each image adds, after its
   block, a `Rect` (ink, width 2, no fill) with the text `alt\nfile`, where
   `file` is the last path segment of the target without query and fragment.
   An empty part is left out (no `Rect` if both are). A block of only images
   draws no text. In a table cell only the alt is kept.
9. **Tables**: a `Grid` (ink, width 2, no axes), as wide as the header. Cells
   are uniform and large enough for the widest and tallest cell text at
   `BODY_SIZE_PX`. Row 0 is filled with palette colour 4 (blue). Empty and
   missing cells have no text. A table over `GRID_MAX_CELLS` rows or columns
   stays text, one line per row, so no cell is lost. A wide table is not
   wrapped.

## Alternatives considered

- **Add `☐` `☑` to the four font subsets** — outside T225's files; can be done
  later and only changes two characters here.
- **URL as its own text shape in a palette colour** — inline placement after
  wrapped and multi-line paragraphs, for no gain over the band.

## Consequences

- `--from-md` output of notes with these constructs changes shape.
- The block tree of ADR-T222-1 does not change.
