---
id: T221
title: Bold, italic, code and strikethrough in text blocks
status: ready
wave: 96
branch: task/T221-inline-styles-in-text-blocks
depends_on: []
adrs: []
feature: "[[Text blocks]]"
tutorial: ""
tags: [task, core, text, gfx]
---

# T221 Bold, italic, code and strikethrough in text blocks

## Goal

A text block shows `**bold**`, `*italic*`, `***bold italic***`, `` `code` ``, `~~struck~~` and fenced code blocks with real styles, the way `$…$` already shows a formula: the markers are part of the text, the committed block draws the styled result, and edit mode shows the source. Code spans and code blocks are where text is code: nothing inside them is styled or typeset, so `*` in code is always a plain `*`, as it is in `$…$`. It is what [[T222 Full Markdown in the converter]] needs to keep emphasis and code instead of dropping them.

## Known facts (2026-12-17)

Read from the code, not yet run:

- Text is laid out on a monospaced grid ([[ADR-T29-1 Text shape with monospaced layout and an embedded font]]) with one embedded face, `assets/fonts/AdwaitaMono-Regular-subset.ttf`: one weight, upright. It is loaded in `src/shell/app.rs`.
- Markup already lives inside the text: `text_layout::has_markup`, `typeset` and `bounds` lay out `$…$` formulas ([[ADR-T30-1 TeX subset, box layout and metrics]]); `source_bounds` and `fit_source` measure the raw text for edit mode.
- A text block has one colour (`Style::color`). Shape text and grid cell text ([[ADR-T31-1 Shape text prototype behind a switch]]) go through the same layout.
- Exports draw text too: `crates/draw-core/src/core/svg.rs` and `snapshot_image.rs`.
- The file format is version 1 and stores the text as written, so markup in the text needs no format change.

## Spec

Proposed design (to settle in the spec step, with an ADR):

- **Syntax** — the CommonMark inline rules for `*`, `_`, `**`, `__`, `` ` `` (any run length), plus `~~` from GFM, on one line, with left- and right-flanking delimiter runs. `\*`, `\_`, `` \` ``, `\~` are literal. Nothing inside `$…$` or a code span is styled. A marker with no partner is plain text.
- **Code blocks** — a line that is only ` ``` ` (three or more backticks, or `~~~`, optionally followed by an info string such as `cpp`) opens a code block; the next line with a fence of the same character and at least the same length closes it, and an unclosed block runs to the end of the text. The lines between are code: no styles, no formulas, no escapes. The fence lines are hidden in the committed block. The info string is kept in the layout run (`lang`) so syntax highlighting can be added later; for now it changes nothing.
- **Layout** — `typeset` gives each run a style (`regular`, `bold`, `italic`, `bold italic`, `code`, plus a `struck` flag). Markers take no cells in the committed block, so `bounds` shrinks with them; `source_bounds` is unchanged.
- **Fonts** — Adwaita Mono Bold, Italic and Bold Italic subsets, cut with the same script as the regular face. Every glyph keeps the 0.6 em advance, so the grid does not change.
- **Drawing** — code spans get the theme's code colour and a background band one cell tall; a code block gets one background box as wide as its longest line and as tall as its lines; struck runs get a line through the middle of the x-height. Screen, SVG and PNG draw the same thing.
- **Editing** — edit mode shows the source, as with formulas. No shortcut to add styles.

Acceptance criteria:

- **AC-1** — Each marker kind gives the expected runs, and unmatched or escaped markers stay plain text. *Tests:* `text_layout` `inline_styles_give_runs`, `unmatched_and_escaped_markers_are_plain`.
- **AC-2** — Common contest text does not turn styled by accident: `a*b`, `2 * 3`, `x_1`, `snake_case_name` and `a ** b` stay plain. *Test:* `text_layout` `arithmetic_and_identifiers_stay_plain`.
- **AC-3** — Markers inside `$…$` and code spans are kept as written, and a formula inside bold text is still typeset. *Test:* `text_layout` `styles_and_formulas_do_not_mix`.
- **AC-4** — A committed block's bounds leave out the markers; edit mode measures the source. *Test:* `text_layout` `bounds_skip_markers_source_bounds_keep_them`.
- **AC-5** — The three new faces are loaded and every glyph of each has the same advance as the regular face. *Test:* `font_faces_share_the_advance`.
- **AC-6** — SVG and PNG exports draw bold, italic, code and struck runs. *Tests:* `svg` `exports_inline_styles`, `snapshot_image` `draws_inline_styles`.
- **AC-7** — A fenced code block keeps every character of its lines as written, `*`, `_`, `$` and `\` included; its fence lines take no cells; an unclosed block runs to the end; the info string is kept and changes nothing. *Tests:* `text_layout` `code_blocks_are_literal`, `unclosed_code_block_runs_to_the_end`, `code_block_keeps_its_info_string`.
- **AC-8** — A code block is drawn with one background box on screen, in SVG and in PNG. *Tests:* `svg` `exports_code_blocks`, `snapshot_image` `draws_code_blocks`.
- **AC-9** — Layout stays total: any text gives runs whose bytes cover the text once. *Test:* proptest `inline_runs_cover_the_text`.

## Decided with the owner (2026-12-17)

Under the CommonMark rules `a*b*c` outside a formula makes `b` italic. This is accepted, with no file format change: `*` that must stay literal goes in `$…$`, in a code span or a code block, or is written `\*`. The owner's two drawings hold none of `*`, `_`, `~`, `` ` ``.

## Out of scope

- Headings, lists and links inside a text block: they belong to the converter ([[T222 Full Markdown in the converter]]).
- Proportional fonts and other font sizes inside one block.
- Shortcuts or toolbar buttons that add styles.
- Syntax highlighting in code blocks (the info string is kept for it).

## Files owned

- `crates/draw-core/src/core/text_layout.rs`
- `crates/draw-core/src/core/svg.rs`
- `crates/draw-core/src/core/snapshot_image.rs`
- `crates/draw-gfx/` (glyph faces only)
- `src/shell/app.rs` (font loading only)
- `assets/fonts/` (the three new subsets and their licence)
- `site/src/text-and-formulas.md`
- `docs/decisions/ADR-T221-1 Inline styles as markup in the text.md`
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T221): specify inline styles in text blocks` (on `main`)
- [ ] tests — `test(T221): pin inline styles`
- [ ] models — `feat(T221): add styled runs to the text layout`
- [ ] behaviour — `feat(T221): draw bold, italic, code and struck text`
- [ ] quality — `chore(T221): pass clippy and rustfmt`
- [ ] docs — `docs(T221): document inline styles`

## Log

- 2026-12-17 — written from the owner's request: the Markdown converter must keep bold, italic and code with proper support, not drop them.
- 2026-12-17 — the owner accepts the CommonMark rule for `*` and adds fenced code blocks inside text blocks, so code and math keep a plain `*`; highlighting maybe later.
