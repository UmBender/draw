---
id: ADR-T283-1
title: Stroke times beside the shapes
status: accepted
kind: decision        # decision | rollback
date: 2026-12-30
task: T283
builds_on: [ADR-0003, ADR-T74-1, ADR-T108-1, ADR-T249-1]
amends: [ADR-T74-1, ADR-T108-1, ADR-T249-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, core, storage]
---

# ADR-T283-1 Stroke times beside the shapes

## Context

A study tool wants to know how long the writing of a question took. For that
the document must keep when each pen stroke started and ended, and must not
lose the time of strokes that were erased later. Most drawings never record
times: their memory, their file and their undo steps must stay as they are.

The core has no clock ([[ADR-0003 Headless core and thin shell]]). Two facts
of the present code help: an id is never used twice in a document, and undo
and redo put a shape back under the id it had.

## Decision

1. **A table beside the shapes.** `Document` keeps a map from `ShapeId` to
   `StrokeTimes { start_ms, end_ms }`, wall-clock UTC in milliseconds since
   1970. `Shape` does not change. An entry is added when the pen commits a
   stroke and is never removed by an edit, like the id counter. It is not
   part of a `Transaction`.
2. **Erased time is derived.** An entry whose id is not in the document, or
   names a shape that is no longer a stroke, counts as erased. The total of a
   page is the sum of these durations plus a number that came from the file.
   So erasing adds to the total and undoing the erase takes it back, with no
   new kind of edit.
3. **What follows from the rule:**
   - moving, restyling, resizing, restacking and locking keep the id, so they
     keep the times;
   - a pasted or duplicated stroke has a new id and no times, so writing is
     not counted twice; after a cut, the time stays in the total;
   - a stroke turned into a shape (`Z` or hold to shape) gives its time to
     the total, and undo gives it back to the stroke;
   - an undone stroke counts as erased, and redo takes that back: the writing
     happened;
   - a scribble that erases is a pen stroke, so its own time counts too;
   - a duplicated page starts with no times and a total of zero; a deleted
     page takes its times with it, and undo brings both back.
4. **The shell gives the time.** `Editor::set_wall_clock(Option<u64>)` tells
   the core the present time before a press and before a release. Recording is
   on while it is `Some`; the default is `None`. A stroke gets times only when
   the clock was set at both ends. If the clock went back in between, the end
   is the start.
5. **Range.** A time and a total are at most `MAX_TIME_MS` = 253402300799999,
   the last millisecond of the year 9999. A stroke outside it gets no times,
   and the total stops there, so a file that was written always loads.
6. **Format.** The `[document]` section may end with these records, after
   `locked` and `background`:

   ```text
   time 4 1798650000000 1798650000850
   time 7 1798650001200 1798650001900
   erased 5400
   ```

   `time` is the id, the start and the end, in growing order of the id.
   `erased` is the number of point 2, written only above zero.
7. **File version 3** has these records. It is written only when a page has
   times or a total; any other drawing is version 1 or 2 by the rules of
   ADR-T249-1, with the same bytes as before. A save first adds the erased
   entries to `erased`, so a file never says when an erased stroke was made.
8. **Snapshot version 5** has the same records and is written only when there
   are times. It keeps the entries of erased strokes, because its history can
   bring them back. The clock and the start of a stroke still being drawn are
   not saved: that stroke has no times after a restore, and the shell turns
   recording on again.
9. **Reading.** A missing or extra field, a number out of range, an end before
   its start, an id not below `next-id`, ids that do not grow, or either record
   in an older version is refused with the line. An id that is not a stroke of
   the document is accepted and counts as erased.

## Alternatives considered

- **A field in `Shape::Stroke`** — every stroke of every drawing would grow,
  each place that builds or compares a stroke would change, and a copy would
  carry the times unless each kind of copy removed them.
- **Edits for the times and for the total** — every way to remove a stroke
  (eraser, scribble, cut, clear, recognition) would have to add them, and one
  forgotten place would lose time without a sign.
- **Times of the erased strokes in the file** — more data about the person
  than the total that was asked for.
- **A clock inside the core** — against ADR-0003, and tests would depend on it.

## Consequences

- A document without times holds one empty map and one number more.
- The table grows with each recorded stroke, erased or not, until the drawing
  is opened again: about 24 bytes each.
- Older builds refuse a drawing with times, with their message about the
  version. All other drawings still open in them.
- The total is computed on request by going over the table. It is not for use
  in each frame.

## Rollback plan

Revert the T283 commits before a release. After one, a build must keep reading
version 3, so only the recording can be reverted.
