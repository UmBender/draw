---
id: ADR-T200-1
title: Frame context, marks and segments
status: accepted
kind: decision
date: 2026-12-01
task: T200
builds_on: [ADR-T24-5, ADR-T116-1]
amends: [ADR-T47-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T200-1 Frame context, marks and segments

## Context

The flight recorder of [[ADR-T47-1 Flight recorder and capped session log]]
keeps 4 096 records, which covered 22 s to 57 s in the dumps measured, and
a frame record has no zoom. "It got slow when I zoomed out" cannot be found
in the data ([[Diagnostics 2 proposal]], idea D1). The owner accepted D1
with numbered marks only, zoom bands `far` under 50 %, `mid` from 50 % to
200 % and `near` above 200 %, and dumps that keep the raw records.

## Decision

1. **Frame record.** `Event::Frame` carries, besides the redraw kind and the
   shape count, the CPU time, the present time and the zoom in thousandths
   (`1000` is 100 %). A `Record` stays at most 32 bytes. Its line reads
   `frame full 1.234+0.500 ms 9 shapes zoom 100%`.
2. **What the two times include.**
   - *CPU* is as before: from the start of the frame's rendering to the end
     of the overlay, so it includes building and submitting the GPU command
     lists (GL calls are issued as the frame is drawn).
   - *Present* is the time spent in `Platform::next_frame` after a frame
     that re-rendered: the buffer swap plus the backend's wait until the
     next frame is due (the Wayland frame callback; on X11 the next event or
     the frame deadline). Both backends swap and wait in one call in
     `draw-sys`, so the two cannot be told apart here; *present* is an upper
     bound for submit and present. Splitting it needs a seam in
     `Platform` (a later task).
   - The frame record is therefore written after `next_frame` returns, with
     the time the CPU work ended. The input records, the mark and the dump
     of a frame are still written before the swap, so a dump asked for in
     one frame is on disk before the end-to-end sync answers.
3. **Bands.** Pure functions. Zoom: `far` below 0.5, `mid` from 0.5 to 2.0
   inclusive, `near` above 2.0; a non-finite zoom is `mid` (the camera never
   has one). The app's zoom range (5 % to 2 000 %) contains all three bands.
   Document size by shape count: `<100`, `100-999`, `1k-9k`, `10k+`.
4. **Marks.** `Ctrl+Shift+M` (`MARK_CHORD`) is caught before the editor like
   the dump chord, so it works in every mode and changes nothing in the
   document. Each press takes the next number from 1, records `mark N`,
   writes an `INFO mark N: zoom 25% shapes 120 tool Pen page 1` line and
   ends the open segment. A badge `mark N` shows at the top of the window
   for at least 1.5 s and goes at the first frame after that; it wakes no
   extra frame, so idle stays at 0 % and no forced frame enters the
   measurements.
5. **Segments.** A segment's key is the zoom band, the tool, the page and
   the size band of a frame. A frame whose key differs opens a *pending*
   segment; frames go to it while the new key holds. When the new key has
   held for 2 s (`HOLD`), the pending segment becomes the open one and the
   old one ends where the change began. If the key goes back, or changes
   again, before that, the pending frames are added to the open segment
   (short passes do not split). The reason of a split is the first field
   that changed, in the order zoom, tool, page, size; a mark ends a segment
   at once.
6. **What a segment keeps.** Start and end (microseconds since start),
   reason, key, zoom and shape ranges, and per redraw kind: the frame count,
   a fixed-bucket histogram of CPU time and one of present time (each with
   its maximum), and the count of frames with CPU time over 16 ms. Buckets
   are quarter octaves from 64 µs (each at most 25 % wide), 64 buckets, the
   last open-ended; p50 and p95 are reported as a value inside the bucket
   that holds the true percentile.
7. **Bounds.** At most 64 closed segments, in a list allocated once. When it
   is full, the oldest is merged into one `earlier` row that counts how many
   it holds. Recording a frame allocates nothing.
8. **Output.** The dump keeps every raw record (owner's decision) and ends
   with a `segments:` section, one line per segment and one per redraw kind
   it saw, `earlier` first when there is one. The report of T201 is built
   from it.
9. **Tablet tool lines.** `draw.log` keeps the first `tablet tool added` and
   the first `tablet tool removed` line of a session; later ones are counted
   and written as one line before the exit line.
10. **Privacy.** Marks and segments hold numbers and enums only; no typed
    text can enter them.

## Alternatives considered

- **Segments computed from the ring** — the ring forgets within a minute.
- **A float zoom in the record** — `Event` is `Eq`, and thousandths are
  exact enough for bands and reports.
- **Present measured inside `draw-sys`** — outside this task's files; a
  later seam can make *present* exact.
- **A badge that wakes the loop until it fades** — extra frames would enter
  the very segment being measured.
- **Named marks** — need a text prompt; the owner chose numbered marks.
- **Split at the moment the hold is confirmed** — the 2 s of frames before
  would land in the old segment; the pending segment keeps them apart.

## Consequences

- A whole session is summed whatever the ring forgot, at a cost of a few
  increments per frame and about 2 KiB per segment (about 130 KiB at most).
- The frame record is written after the swap, one lock more per frame.
- On X11 *present* includes the wait for the next event when the loop was
  not asked for another frame, so it reads high on a quiet screen; the
  report must say what it includes.

## Rollback plan

Revert the T200 commits: `diag/segment.rs` goes, `Event::Frame` loses the
two fields, the mark chord and badge go from `app.rs`. A new ADR records the
rollback.
