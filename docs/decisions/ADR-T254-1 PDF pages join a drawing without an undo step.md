---
id: ADR-T254-1
title: PDF pages join a drawing without an undo step
status: accepted
date: 2026-12-23
task: T254
builds_on: [ADR-T228-1, ADR-T250-1, ADR-T252-1, ADR-T253-1]
amends: [ADR-T250-1]
supersedes: []
reverts: []
tags: [adr, android, core, ui]
---

# ADR-T254-1 PDF pages join a drawing without an undo step

## Context

The pages of a PDF arrive one at a time ([[ADR-T253-1 PDF pages arrive one at a time as PNG files]])
while the first ones are already being written on. `PageAction::Add` cannot add
them: it shows the new page, cancels the gesture in progress and records an undo
step ([[ADR-T250-1]]). With it, a page that arrives would take the pen away, and
*Undo* would remove that page instead of the last stroke.

Checking a page file decodes its PNG, which takes longer than a frame.

## Decision

- Two methods of `Editor` add an image page from outside: `insert_image_page`
  puts a new page in the drawing, `fill_blank_page` gives an image to a page that
  has nothing. Neither changes which page is shown, cancels a gesture nor records
  an undo step, like `load_background` ([[ADR-T228-1]]).
- `insert_image_page` empties the page log, because its entries hold page numbers
  that are no longer right. The history of each page stays.
- A page is not added while a gesture or a text edit is open: it waits.
- One worker thread of the shell reads and checks the page files. `draw-core`
  stays free of threads.
- The state of the flow is a plain value in the shell. The platform, the worker
  and the files stay in a driver that the main loop owns, so the interface is
  tested without them.

## Alternatives considered

- **One undo step for each page.** *Undo* while pages arrive would remove a page
  nobody was looking at.
- **One undo step for the whole import.** It would have to be amended with each
  page, between strokes that have steps of their own.
- **Wait for all pages, then add them.** Against the criterion that the first page
  can be written on at once.

## Consequences

- Adding PDF pages cannot be undone; pages are deleted in the Pages panel.
- After an import, *Undo* no longer brings back a page that was deleted or moved
  before it.

## Rollback plan

Revert the commits of T254. Files written meanwhile stay valid: the format does
not change.
