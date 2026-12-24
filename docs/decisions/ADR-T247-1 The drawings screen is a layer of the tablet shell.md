---
id: ADR-T247-1
title: The drawings screen is a layer of the tablet shell
status: accepted
kind: decision        # decision | rollback
date: 2026-12-23
task: T247
builds_on: [ADR-T231-1, ADR-T246-1, ADR-T243-1, ADR-T24-5]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, ui]
---

# ADR-T247-1 The drawings screen is a layer of the tablet shell

## Context

[[T247 Drawings screen]] adds the first screen that is not the canvas. Input
reaches the canvas by several ways (mouse, fingers, pen, gestures, Back), and
the operations on drawings need the `DrawingStore`, which the input phase does
not have. Previews need the GPU, which only the main thread has.

## Decision

1. The screen is an `Option<DrawingsScreen>` in `TabletShell`. While it is
   there it covers the window and takes every event; nothing reaches the
   editor or the touch router.
2. The screen never touches files while it handles input. A tap leaves one
   `ScreenRequest`, and the main loop serves it with the store after the input
   phase, as exports do.
3. A cancelled touch does nothing, so the Back gesture never opens a card.
4. Previews are made on the main thread, at most one per frame, only for the
   cards in view. The loop asks for another frame only while one is missing.
5. A preview is a PNG in `<state folder>/previews`, named by a hash of the
   path, the date and the size of the drawing. A changed drawing has another
   name, so there is nothing to compare; files that no drawing names are
   removed when the screen opens.

## Consequences

- Back on the canvas no longer leaves draw: it opens the screen, and Back
  there leaves (decision 7 of [[Tablet flows proposal]]).
- Opening one very large drawing for its preview can make one frame late.
- A renamed drawing gets its preview made again, once.
- The previews may be deleted at any time; they are made again.
