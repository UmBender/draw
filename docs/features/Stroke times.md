---
title: Stroke times
task: "[[T283 Stroke times in the document]]"
adrs: ["[[ADR-T283-1 Stroke times beside the shapes]]"]
tutorial: ""
shortcuts: []
tags: [feature, core, format]
---

# Stroke times

## What it does

A drawing can keep when each pen stroke started and ended, and how long the
strokes that were erased later took. A study tool can then tell how long the
writing of a question took. Recording is off by default, and a drawing without
times is saved with the same bytes as before.

## How to use

There is nothing to press yet: no command, flag or setting turns recording on.
That comes with [[T232 Stroke times and session mode]]. For now this is an
interface of `draw-core`:

| Action | Call |
|--------|------|
| Record | `Editor::set_wall_clock(Some(now_ms))` before each press and before each release |
| Stop recording | `Editor::set_wall_clock(None)` |
| Read the times of a stroke | `Document::stroke_times(id)`: start, end and duration |
| Read the erased time of a page | `Document::erased_ms()` |

All times are in milliseconds, and a start or an end counts from 1970 UTC.

## How it works

- The core reads no clock ([[ADR-0003 Headless core and thin shell]]). The pen
  (`crates/draw-core/src/core/tools/pen.rs`) takes the time it was given at the
  press and at the release, and records the pair when the stroke is committed.
- `Document` keeps the times in a table beside the shapes, by the id of the
  stroke. No edit removes an entry, so undo and redo need nothing new.
- An entry whose id is not a stroke of the page now counts as erased. The total
  of the page is computed from those entries, plus the number read from the
  file. Undoing an erase takes the time out of the total again.

| What happens to a stroke | Its times |
|--------------------------|-----------|
| Moved, resized, restyled, restacked or locked | kept |
| Duplicated, or copied and pasted | the original keeps them, the copy has none |
| Cut and pasted | in the total; the pasted stroke has none |
| Erased, deleted or undone | in the total, until it is back |
| Turned into a shape | in the total; undo gives them back |
| A scribble that erases | in the total |
| On a duplicated page | the copy has no times and no total |

### In the files

Both records come at the end of the `[document]` section of a page:

```text
time 4 1798650000000 1798650000850
time 7 1798650001200 1798650001900
erased 5400
```

`time` is the id, the start and the end; `erased` is the total of the page. A
drawing with either is written as `draw-file 3`, and its snapshot as version 5
([[Editor snapshots]]). A file has the erased time only as this total, never
when an erased stroke was made. A snapshot keeps the entries of erased strokes,
because its undo history can bring them back. Damaged times are refused with
the line, as any damaged file.

Tests: `stroke_times_*`, `copies_have_no_stroke_times`, `erased_*` and
`recognized_stroke_leaves_its_writing_time` in the core, and
`tests/files.rs` with the fixture `tests/files/v3-times.draw`.

## Limits

- Only the pen records times. The other tools and typed text have none.
- Older builds refuse a drawing with times, with a message about its version.
- A deleted page takes its times and its total with it.
- A stroke that was being drawn when a snapshot was saved has no times after
  it is loaded, and recording is off until the clock is set again.
- If the clock goes back during a stroke, its end is its start.
- The table grows by about 24 bytes for each recorded stroke, erased ones too,
  until the drawing is opened again.
- `Document::erased_ms` goes over the whole table: it is not for every frame.
- The times are stored, not shown or analysed.
