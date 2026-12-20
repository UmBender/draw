---
id: ADR-T224-1
title: Fenced code blocks in text blocks
status: accepted
kind: decision
date: 2026-12-20
task: T224
builds_on: ["[[ADR-T221-1 Inline styles as markup in the text]]"]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T224-1 Fenced code blocks in text blocks

## Context

Contest notes hold code, where `*`, `_`, `$` and `\` must stay plain characters. The converter ([[T222 Full Markdown in the converter]]) needs fenced code blocks to survive. ADR-T221-1 gives text blocks inline runs and a code band; it stays as it is.

## Decision

- **Opening fence**: a line that starts, with no indent, with three or more backticks or three or more `~`. The rest of the line, trimmed of white space, is the info string. A backtick fence whose info string holds a backtick is not a fence, so `` ```a``` `` stays a code span.
- **Closing fence**: a line that starts, with no indent, with at least as many of the same character as the opening fence, followed by white space only. An unclosed block runs to the end of the text.
- **Runs**: the content lines are `RunKind::Text` runs of `InlineStyle::Code`, taken as written: no inline rules, formulas or escapes. `InlineRun` gains `lang: Option<(usize, usize)>`, the byte range of the info string, set on the content runs of a block with one and `None` everywhere else.
- **Cells**: fence lines are `RunKind::Marker` runs. A fence line takes the newline after it; the last line of the text takes the newline before it, if no other fence line took it. So `x`, a fence, `a`, a fence, `y` shows the three lines `x`, `a`, `y`.
- **Box**: `decorations` gives one `Decoration::CodeBand` per block instead of one per line: from the left edge to the longest line, over all its content lines, blank ones included. A block with no characters has no box. No padding, and the colour and alpha of the code span band. No new `Decoration` variant, so screen, SVG and PNG draw it with the T221 code.

(Unattended choices for the owner to review: no indented fences, the backtick rule for the info string, and no padding.)

## Alternatives considered

- **Fences indented by up to three spaces (CommonMark)** — the task note says the line is only the fence; the converter can strip the indent.
- **A new run kind or `Decoration` variant for blocks** — every consumer would have to handle it for the same picture.
- **The info string as an owned `String`** — `InlineRun` would stop being `Copy`.
- **Half a cell of padding** — the box would leave the block's bounds or move the code off the cell grid.

## Consequences

- A text that already has a line starting with ```` ``` ```` or `~~~` changes look: that line is hidden and what follows is code.
- Syntax highlighting can read the language from `lang`.

## Rollback plan

Revert the T224 commits; fence lines show as plain text again. Files keep their text. Record it as a rollback ADR.
