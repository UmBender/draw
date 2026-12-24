---
id: ADR-T240-1
title: The open drawing is always in a file
status: accepted
kind: decision
date: 2026-12-22
task: T240
builds_on: [ADR-0014, ADR-T12-1, ADR-T24-5, ADR-T94-1, ADR-T108-1, ADR-T216-1, ADR-T229-1]
amends: [ADR-T12-1, ADR-T229-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, storage]
---

# ADR-T240-1 The open drawing is always in a file

## Context

A tablet has no `Ctrl+S`, and Android can end a paused app at any time. The
autosave of [[ADR-T94-1 Autosave captured on input and written off the frame]]
runs on input at most every 30 s, so the last strokes before a rest are not
saved, and it is read back only with `--recover`. The loop sleeps without a
timeout ([[ADR-T12-1 Blocking event loop with cached frame]]), so nothing can
happen "two seconds later". `onPause` only queues a command and returns before
the shell has seen it.

## Decision

1. With the tablet interface a `DrawingStore` owns the file of the open
   drawing: a normal `.draw` file in the files folder, named by
   `file::default_path`. The file wins over the snapshot autosave, which stays
   for crash recovery only.
2. A save is due 2 s after the last document change, outside gestures and text
   edits. The main thread clones the document; a thread makes the text and
   writes it.
3. `Platform::wake_within(Option<Duration>)` limits the next idle sleep. The
   shell passes a limit only while a save waits or runs, so an idle app still
   uses no CPU. The default does nothing.
4. `<state folder>/last-drawing` holds the path of the open drawing. It is
   written after the drawing, so it never names a file that was not written.
5. On Android `onPause` blocks until the app thread has finished one loop turn
   after it took the pause. That turn writes the pending change.

## Alternatives considered

- **A thread that sleeps 2 s and then writes** — it needs a copy of the
  document at every change, inside the frame budget.
- **Open the newest file of the folder** — a copied or restored file would
  open instead of the last one used.
- **A shorter autosave interval** — still nothing after the last input, and a
  snapshot is not a drawing the user can open or share.

## Consequences

- One or a few extra wakes after each burst of changes; none when idle.
- `onPause` takes as long as one write. Android allows 5 s.
- Windows keeps the default `wake_within`: `--tablet-ui` there saves at the
  first input after the 2 s, and on exit.

## Rollback plan

Revert the T240 commits. The `.draw` files stay readable by `draw file.draw`.
