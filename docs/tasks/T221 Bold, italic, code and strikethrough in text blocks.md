---
id: T221
title: Bold, italic, code and strikethrough in text blocks
status: review
wave: 96
branch: task/T221-inline-styles-in-text-blocks
depends_on: []
adrs: ["[[ADR-T221-1 Inline styles as markup in the text]]"]
feature: "[[Text blocks]]"
tutorial: ""
tags: [task, core, text, gfx]
---

# T221 Bold, italic, code and strikethrough in text blocks

## Goal

A text block shows `**bold**`, `*italic*`, `***bold italic***`, `` `code` `` and `~~struck~~` with real styles, the way `$…$` already shows a formula: the markers are part of the text, the committed block draws the styled result, and edit mode shows the source. Code spans are where text is code: nothing inside them is styled or typeset, so `*` in code is always a plain `*`, as it is in `$…$`. Fenced code blocks are [[T224 Fenced code blocks in text blocks]]. It is what [[T222 Full Markdown in the converter]] needs to keep emphasis and code instead of dropping them.

## Known facts (2026-12-17)

Read from the code, not yet run:

- Text is laid out on a monospaced grid ([[ADR-T29-1 Text shape with monospaced layout and an embedded font]]) with one embedded face, `assets/fonts/AdwaitaMono-Regular-subset.ttf`: one weight, upright. It is loaded in `src/shell/app.rs`.
- Markup already lives inside the text: `text_layout::has_markup`, `typeset` and `bounds` lay out `$…$` formulas ([[ADR-T30-1 TeX subset, box layout and metrics]]); `source_bounds` and `fit_source` measure the raw text for edit mode.
- A text block has one colour (`Style::color`). Shape text and grid cell text ([[ADR-T31-1 Shape text prototype behind a switch]]) go through the same layout.
- Exports draw text too: `crates/draw-core/src/core/svg.rs` and `snapshot_image.rs`.
- The file format is version 1 and stores the text as written, so markup in the text needs no format change.

## Spec

Settled in [[ADR-T221-1 Inline styles as markup in the text]]. Contract for the implementation:

- **Files and signatures** — in `text_layout.rs`:
  - `pub enum InlineStyle { Regular, Bold, Italic, BoldItalic, Code }` (`Debug, Clone, Copy, PartialEq, Eq, Hash, Default`, default `Regular`).
  - `pub enum RunKind { Text, Marker, Formula }` (same derives, default `Text`).
  - `pub struct InlineRun { pub start: usize, pub end: usize, pub style: InlineStyle, pub struck: bool, pub kind: RunKind }` (`Debug, Clone, Copy, PartialEq, Eq`): byte range `start..end` of the text.
  - `pub fn inline_runs(text: &str) -> Vec<InlineRun>`: total, the runs in order, non-empty, contiguous from 0 to `text.len()`, every bound a `char` boundary. Each delimiter run that pairs (`**`, `*`, `~~`, a backtick run) and each escape backslash is its own `Marker` run; each `$…$` formula is one `Formula` run with the dollars, carrying the enclosing style; every other byte is `Text`; adjacent `Text` runs with equal `(style, struck)` merge. Empty text gives no runs.
  - `pub fn has_styles(text: &str) -> bool`: some run is a `Marker`.
  - `pub enum Decoration { CodeBand { min: Vec2, max: Vec2 }, Strike { a: Vec2, b: Vec2, width: f32 } }` (`Debug, Clone, Copy, PartialEq`), em, from the block's top-left like `tex::Layout`.
  - `pub fn decorations(text: &str) -> Vec<Decoration>`: one `CodeBand` per code span (its cells, one line tall: `y` from the line top to line top + `LINE_HEIGHT`), one `Strike` per struck run of each line (`y` = line top + `BASELINE - STRIKE_RISE`, from the left of its first cell to the right of its last).
  - `pub const STRIKE_RISE: f32 = 0.265;` (half the x-height of Adwaita Mono, 530/1000 em) and `pub const STRIKE_WIDTH: f32 = 0.06;`.
  - `has_markup(text)` becomes `text.contains('$') || has_styles(text)`, so `bounds`, `fit`, `typeset` take the styled path; `source_bounds` and `fit_source` do not change.
  - `typeset(text)` of styled text: marker runs give no ink and no cells; a text glyph in a `Bold`, `Italic`, `BoldItalic` run gets `Face::TextBold`, `Face::TextItalic`, `Face::TextBoldItalic`; `Code` and `Regular` glyphs keep `Face::Text`; formulas are laid out as before, wherever they are.
- **`tex::Face`** (`crates/draw-core/src/core/tex/glyphs.rs`) gains `TextBold`, `TextItalic`, `TextBoldItalic`; `math_glyph_metrics` treats them like `Text`.
- **Fonts** — `assets/fonts/AdwaitaMono-{Bold,Italic,BoldItalic}-subset.ttf`, cut with the README's `pyftsubset` command; the shell atlas (`src/shell/glyphs.rs`) and the export outlines draw each face with its font, falling back to the regular face when one is missing. `src/shell/app.rs` loads them like the math face.
- **Exports** — `svg.rs` writes a `<rect>` per `CodeBand` (text colour, `fill-opacity="0.12"`) before the glyphs and a `<line>` per `Strike` (text colour, `stroke-width` = `STRIKE_WIDTH × size`) after them; glyph defs are keyed by face, so a bold `a` and a regular `a` are two defs. `snapshot_image.rs` paints the same bands and strikes. The screen (`crates/draw-gfx/src/text.rs` and `src/shell/render.rs`) adds strikes to the chunk's rules and draws bands in a mesh of their own, under the glyphs.
- **Syntax rules pinned by the tests** — CommonMark 0.31 delimiter runs (left/right flanking, `_` not intraword, the rule of 3), per line; `~~` pairs only with `~~` (a single `~` is plain); a backtick run closes on the next run of the same length on the line, with one leading and trailing space stripped when both are there (as in CommonMark), and nothing inside is styled, escaped or typeset; `\*`, `\_`, `` \` ``, `\~` are a `Marker` backslash and a plain character; any other backslash (including `\$`) is `Text`; a `$` opens a formula only outside code spans, as `tex::parse` finds them (unescaped `$` to the next unescaped `$`).

Original proposal (kept for reference):

- **Syntax** — the CommonMark inline rules for `*`, `_`, `**`, `__`, `` ` `` (any run length), plus `~~` from GFM, on one line, with left- and right-flanking delimiter runs. `\*`, `\_`, `` \` ``, `\~` are literal. Nothing inside `$…$` or a code span is styled. A marker with no partner is plain text.
- **Layout** — `typeset` gives each run a style (`regular`, `bold`, `italic`, `bold italic`, `code`, plus a `struck` flag). Markers take no cells in the committed block, so `bounds` shrinks with them; `source_bounds` is unchanged.
- **Fonts** — Adwaita Mono Bold, Italic and Bold Italic subsets, cut with the same script as the regular face. Every glyph keeps the 0.6 em advance, so the grid does not change.
- **Drawing** — code spans get the theme's code colour and a background band one cell tall; struck runs get a line through the middle of the x-height. Screen, SVG and PNG draw the same thing.
- **Editing** — edit mode shows the source, as with formulas. No shortcut to add styles.

Acceptance criteria:

- **AC-1** — Each marker kind gives the expected runs (`**b**`, `__b__`, `*i*`, `_i_`, `***bi***`, `` `c` ``, ``` ``a`b`` ```, `~~s~~`, `**~~bs~~**`), `typeset` gives the matching faces with markers taking no cells, and unmatched (`**a`, `` `a ``, `~a~`) or escaped (`\*a\*`) markers stay plain text. *Tests:* `text_layout::tests` `inline_styles_give_runs`, `typeset_gives_styled_faces_without_marker_cells`, `unmatched_and_escaped_markers_are_plain`.
- **AC-2** — Common contest text does not turn styled by accident: `a*b`, `2 * 3`, `x_1`, `snake_case_name`, `a ** b` and `a ~ b` give one `Text` run and `has_styles` is false. *Test:* `text_layout::tests` `arithmetic_and_identifiers_stay_plain`.
- **AC-3** — Markers inside `$…$` (`$a*b*c$`) and code spans (`` `*a*` ``, `` `$x$` ``) are kept as written, and a formula inside bold text (`**a $x$ b**`) is one `Formula` run with style `Bold` and is still typeset (math-face ink). *Test:* `text_layout::tests` `styles_and_formulas_do_not_mix`.
- **AC-4** — A committed block's bounds leave out the markers (`**ab**` is 2 cells wide, `` a `b` `` 3, two lines keep two lines); edit mode measures the source (6 and 5 cells). *Test:* `text_layout::tests` `bounds_skip_markers_source_bounds_keep_them`.
- **AC-5** — The three new faces load and every glyph of each has the regular face's 600/1000 advance (read with `ttf_parser` from the embedded bytes). *Test:* `src/shell/app.rs` `tests::font_faces_share_the_advance`.
- **AC-6** — SVG and PNG exports draw bold, italic, code and struck runs: the SVG has distinct glyph defs per face, one band `<rect>` and one strike `<line>`; the PNG of `` `ab` `` has band-tinted pixels where the plain `ab` has none, and `~~ab~~` has ink across the middle that `ab` lacks. Decorations are pinned in `decorations_place_bands_and_strikes`. *Tests:* `svg::tests` `exports_inline_styles`, `crates/draw-gfx/tests/text.rs` `draws_inline_styles` (the screen path renders the PNG too), `text_layout::tests` `decorations_place_bands_and_strikes`.
- **AC-7** — Layout stays total: any text gives runs that are non-empty, contiguous, on `char` boundaries and cover the text once, and `bounds` is finite. *Test:* `text_layout::tests` proptest `inline_runs_cover_the_text`.

## Decided with the owner (2026-12-17)

Under the CommonMark rules `a*b*c` outside a formula makes `b` italic. This is accepted, with no file format change: `*` that must stay literal goes in `$…$`, in a code span or a code block, or is written `\*`. The owner's two drawings hold none of `*`, `_`, `~`, `` ` ``.

## Out of scope

- Headings, lists and links inside a text block: they belong to the converter ([[T222 Full Markdown in the converter]]).
- Proportional fonts and other font sizes inside one block.
- Shortcuts or toolbar buttons that add styles.
- Fenced code blocks: [[T224 Fenced code blocks in text blocks]].

## Files owned

- `crates/draw-core/src/core/text_layout.rs`
- `crates/draw-core/src/core/svg.rs`
- `crates/draw-core/src/core/snapshot_image.rs`
- `crates/draw-gfx/` (glyph faces only)
- `src/shell/app.rs` (font loading only)
- `crates/draw-core/src/core/tex/glyphs.rs` (the three `Face` variants and their arms in `math_glyph_metrics` only)
- `src/shell/glyphs.rs` (one font per face in the atlas and the export outlines, regular fallback)
- `src/shell/render.rs` (drawing the code band mesh of a text chunk only)
- `src/shell/retained.rs` (pushing the code band mesh of a text chunk only)
- any file with an exhaustive `match` on `Face` that stops compiling (new arms that behave like `Face::Text` only)
- `assets/fonts/` (the three new subsets and their licence)
- `site/src/text-and-formulas.md`
- `docs/decisions/ADR-T221-1 Inline styles as markup in the text.md`
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T221): specify inline styles in text blocks`
- [x] tests — `test(T221): pin inline styles`
- [x] models — `feat(T221): add styled runs to the text layout`
- [x] behaviour — `feat(T221): draw bold, italic, code and struck text`
- [x] quality — `chore(T221): pass clippy and rustfmt`
- [x] docs — `docs(T221): document inline styles`

## Log

- 2026-12-17 — written from the owner's request: the Markdown converter must keep bold, italic and code with proper support, not drop them.
- 2026-12-17 — the owner accepts the CommonMark rule for `*` and adds fenced code blocks inside text blocks, so code and math keep a plain `*`; highlighting maybe later.
- 2026-12-19 — split in the batch plan (more than 7 ACs): fenced code blocks (old AC-7, AC-8) move to [[T224 Fenced code blocks in text blocks]]; old AC-9 is now AC-7.
- 2026-12-19 — spec step (batch, phase 1): contract, signatures and test names written; [[ADR-T221-1 Inline styles as markup in the text]] proposed.
- 2026-12-19 — UNATTENDED CHOICE: code colour is the block's text colour at 12 % opacity for the band, code glyphs keep the text colour (no new theme colour). Recorded in ADR-T221-1.
- 2026-12-19 — BLOCKED (batch): the implementation needs files outside *Files owned*: `crates/draw-core/src/core/tex/glyphs.rs` (`Face` variants), `src/shell/glyphs.rs` (font per face in the atlas and outlines) and `src/shell/render.rs` (draw the code band mesh); listed under *Needed beyond this list*. The note's "`crates/draw-gfx/` (glyph faces only)" assumed the faces lived there. Tried: keeping styles outside `tex::Face`, but the atlas, the export outlines and `Ink::Glyph` are keyed by `Face`, so a bold glyph cannot reach a bold font without it. Recommended fix: the owner approves the extra files (add them to *Files owned*) and the batch resumes at step 3 (failing tests), which fit in the owned files.
- 2026-12-19 — tests step (batch, phase 1). UNATTENDED CHOICE, contract fixed by the tests: (1) `snapshot_image.rs` is crop geometry only; the PNG is rendered by the screen path, so AC-6's PNG test is `crates/draw-gfx/tests/text.rs` `draws_inline_styles` (not `snapshot_image::tests draws_inline_styles`) and `snapshot_image.rs` does not change. (2) `TextChunk` gains `pub fn bands(&self) -> &Mesh` (one quad per `CodeBand`, block text colour at 12 % alpha, world units); strikes are one `push_rule` quad each in `rules()`. (3) `src/shell/app.rs` gains `pub const TEXT_BOLD_FONT`, `TEXT_ITALIC_FONT`, `TEXT_BOLD_ITALIC_FONT: &[u8]` (`include_bytes!` of the new subsets). (4) The marker runs' own `style`/`struck` are not pinned (tests merge adjacent markers, so `***` may be one run or `*` + `**`). (5) A code span's stripped leading/trailing space is part of the marker runs (no cell). (6) One `Strike` per struck `Text` run of a line; decorations of a line that holds a formula are not pinned (use the typeset glyph positions). (7) `typeset` of styled text without `$` puts glyphs on the plain cell grid (same positions as the text with markers removed) and adds no ink for decorations.
- 2026-12-19 — the owner approves the extra files: `tex/glyphs.rs`, `src/shell/glyphs.rs`, `src/shell/render.rs` and exhaustive `match` arms on `Face` are now in *Files owned*. Unblocked; the batch resumes at step 2 (failing tests).
- 2026-12-19 — models step (batch, phase 2): types, signatures, `Face` variants, `TextChunk::bands` and the three font subsets added; `has_markup` changes with the behaviour step. Fonts: subsets cut from the system Adwaita Mono (`head.fontRevision` 34.08; the embedded regular subset is 34.01), sizes Bold 120 352, Italic 130 132, Bold Italic 129 616 bytes (380 100 in all, beside the regular face's 124 284).
  - Left for behaviour: `inline_runs`, `has_styles`, `decorations` (now `todo!()`), styled `typeset`, `has_markup`; font per face in `src/shell/glyphs.rs` (atlas and `FontOutlines`, now the regular face) and its loading in `app.rs`; `bands` and strikes in `draw-gfx` `text.rs`; band mesh in `render.rs`; `svg.rs` (`Face::Text` is hard-coded at the plain-text path, glyph defs keyed by face); `site/src/text-and-formulas.md`.
- 2026-12-19 — BLOCKED (batch): two committed tests in `text_layout::tests` contradict themselves. `assert_styled(styled, plain, _)` compares each glyph's `char` with the glyph of `plain`, and the next assertion on the same text expects other chars: `styles_and_formulas_do_not_mix` wants `` `$x$` `` to typeset both `xxx` and `$x$`; `unmatched_and_escaped_markers_are_plain` wants `\*a\*` to typeset both `xax` and `*a*`. No code can pass both, and phase 2 may not edit tests. Recommended fix (owner): in the two `assert_styled` calls pass the plain text `"$x$"` instead of `"xxx"` and `"*a*"` instead of `"xax"`; the assertions after the failing line have not run yet.
  - Done (partial behaviour step): `inline_runs`, `has_styles`, `decorations`, styled `typeset` and `has_markup` in `text_layout.rs`; clippy clean on `draw-core`; in `draw-core --lib` only these two tests and `svg::tests::exports_inline_styles` fail.
  - Left: `svg.rs` bands, strikes and per-face defs; fonts per face in `src/shell/glyphs.rs` and `app.rs`; `bands` and strikes in `draw-gfx` `text.rs`; band mesh in `render.rs`; then quality and docs.
- 2026-12-19 — the owner fixes the two contradictory tests: `assert_styled` now takes the plain text `"$x$"` and `"*a*"`; both tests pass with the committed parser. Unblocked; the batch resumes at the behaviour step (remaining: `svg.rs`, fonts per face, `draw-gfx` bands and strikes, `render.rs`).
- 2026-12-19 — BLOCKED (batch): the behaviour step is committed except for one file (`feat(T221): draw styles in exports and text chunks`: SVG, fonts per face, `draw-gfx` bands and strikes, `render.rs`). Three things need the owner:
  1. `src/shell/retained.rs` is not in *Files owned*, and it (not `render.rs`) draws the text chunks, so committed blocks show no code band on screen. No test catches this. Fix: add it to *Files owned*; before the `tc.rules()` push (about line 329) add `if !tc.bands().indices.is_empty() { draws.push(WorldDraw::Alpha(tc.bands())); }`.
  2. `tests::font_faces_share_the_advance` (`src/shell/app.rs`) fails: it wants every glyph 600 wide, but the family's zero-width format characters and unencoded glyphs are 0 (43 of 1423 in the embedded regular face too). Fix: replace the loop over glyph ids with a comparison per character: for every `char` that both `regular` and `face` map, `face.glyph_hor_advance` equals the regular's. Tried in a scratch test with more than 1000 shared characters per face: passes. The docs step must then correct "Every glyph is 600/1000 em wide" in `assets/fonts/README.md`.
  3. clippy `-D warnings` fails on the committed test `draws_inline_styles` (`crates/draw-gfx/tests/text.rs`, six `assert!(….is_empty())`, lint `assert_is_empty`). Fix: `assert_eq!(….len(), 0)`, the same strength.
  - State: in `cargo test --workspace` only the test of point 2 fails; clippy is clean apart from point 3. rustfmt also reformatted the committed tests (whitespace only). `git stash list` holds `batch-T221-2026-12-19`, a scratch diagnostic test, safe to drop.
- 2026-12-20 — the owner resolves the three points: `src/shell/retained.rs` is in *Files owned* and pushes `tc.bands()` before the rules; `font_faces_share_the_advance` compares, per character both faces map, the advance with the regular face (more than 1000 shared characters per face); the committed `is_empty` asserts in `crates/draw-gfx/tests/text.rs` (six) and `text_layout::tests` (one) are `assert_eq!(….len(), 0)`. `scripts/check.sh` green. Unblocked; the batch resumes at the quality step. The docs step still corrects "Every glyph is 600/1000 em wide" in `assets/fonts/README.md`.
- 2026-12-20 — quality step (batch, phase 2): `scripts/check.sh` green (fmt, clippy `-D warnings`, tests, compile-fail, docs) with no code change needed. Left: the docs step. Manual check for the owner: bold, italic, struck text and a code span with its band on screen, in SVG and in PNG.
- 2026-12-20 — docs step (batch, phase 2): the site page *Text & Formulas* and `assets/fonts/README.md` updated, ADR-T221-1 accepted, status `review`. No tutorial (the frontmatter names none). The feature note [[Text blocks]] is not in *Files owned* and is left for the integrator, with `CHANGELOG.md` and the indexes. Manual check, as in the batch plan: each style on screen in light and dark themes, and an SVG export in a browser.
