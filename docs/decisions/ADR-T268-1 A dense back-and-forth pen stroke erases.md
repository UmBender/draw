---
id: ADR-T268-1
title: A dense back-and-forth pen stroke erases
status: accepted
kind: decision
date: 2026-12-24
task: T268
builds_on: [ADR-0003, ADR-0005, ADR-T107-1, ADR-T109-1, ADR-T117-1, ADR-T255-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, eraser, pen]
---

# ADR-T268-1 A dense back-and-forth pen stroke erases

## Context

Scribbling over a drawing with the pen must erase it. Nothing is pressed, so a wrong guess
destroys work, and writing is full of strokes that go back and forth. The core has no
clock, so the speed of the hand is not known.

## Decision

1. **What is a scribble** (`core::scribble`). The stroke is measured along its main
   direction and cut where it turns back. It is a scribble when
   - it turns back at least 5 times,
   - its sweeps are nearly straight: together at least `0.8` of the length of the path,
     which leaves out circles drawn over and over, spirals and springs, and
   - they are close together: from one sweep to the next it moves on by at most `0.25`
     of a sweep, which leaves out waves and words in joined letters.

   Every limit is a ratio, so zoom and size do not matter.
2. **What it covers.** The area is the strip between its sweeps plus the ink itself. A shape
   goes when at least half of its outline is in that area; for a text block, half of its box.
   A table or a long line that is only crossed stays.
3. **Over nothing it is ink.**
4. **Two undo steps**: the stroke, then the removal of the stroke and what it covers. The
   first undo gives the drawings back and leaves the scribble as ink, so a wrong guess
   loses nothing.
5. **Locked shapes, images and page backgrounds** never go and do not count.
6. It is always on, for the pen tool, on every platform.

The owner accepted these rules on 2026-12-24.

## Alternatives considered

- **Everything the scribble touches goes** — one number scribbled out of a table would take
  the table with it.
- **One undo step** — tidier, but after a wrong guess the stroke would be lost.
- **The convex hull as the area** — covers too much when the scribble bends.
- **Hiding the shapes while scribbling** — flickers as the guess changes; left out.

## Consequences

- A flat scribble through the middle of tall letters covers less than half of them and
  erases nothing: it has to go over most of the drawing.
- Dense hatching drawn over earlier ink erases that ink; one undo brings it back.
- The limits are constants, to be tuned after use.

## Rollback plan

Revert the T268 commits. No file format changes.
