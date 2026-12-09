---
id: ADR-T207-1
title: Copy the view through the Ctrl+E readback
status: accepted
kind: decision
date: 2026-12-09
task: T207
builds_on: [ADR-T92-2, ADR-T115-1, ADR-T137-1]
amends: [ADR-T115-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T207-1 Copy the view through the Ctrl+E readback

## Context

`Ctrl+Shift+C` copies the selection as a PNG and does nothing without a
selection ([[ADR-T115-1 Selection image on the clipboard]]). The owner wants
the view on the clipboard too, and the whole drawing through `Ctrl+A` then
`Ctrl+Shift+C`, with no new binding.

## Decision

1. Without a selection, `Ctrl+Shift+C` queues a new `Effect::CopyView`
   (when `can_export`); with one, `Effect::CopyImage(box)` as before.
2. The shell treats `CopyView` like `ExportPng`
   ([[ADR-T92-2 Ctrl+E reads back the document layer]]): it forces a fresh
   layer and waits until no rerender is due, then reads the view back once.
   The pixels are the ones `Ctrl+E` writes; `ExportPng` and `CopyView` in
   the same frame share that one readback.
3. The PNG goes to `Platform::set_clipboard_png`; the log says
   `view copied as a W x H image` or why not.
4. The pending state becomes `ViewWanted { file, clipboard }`, armed by a
   pure function so it is unit-tested without a GPU.

## Alternatives considered

- **A separate chord (`Ctrl+Alt+C`)** — refused by the owner; desktops often
  take `Ctrl+Alt` chords.
- **Rendering the view off-screen like the selection copy** — a second
  path for pixels `Ctrl+E` already reads back.

## Consequences

- `Ctrl+Shift+C` never does nothing outside a text edit or gesture.
- The view is limited by the window size, so no size cap is needed.

## Rollback plan

Drop `Effect::CopyView` and the `clipboard` flag; `ask_copy_image` returns
to doing nothing without a selection. A rollback ADR reverts this one.
