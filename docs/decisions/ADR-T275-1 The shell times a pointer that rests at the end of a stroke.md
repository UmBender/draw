---
id: ADR-T275-1
title: The shell times a pointer that rests at the end of a stroke
status: accepted
kind: decision
date: 2026-12-24
task: T275
builds_on: [ADR-T109-1, ADR-T117-1, ADR-T230-1, ADR-T240-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, pen, input]
---

# ADR-T275-1 The shell times a pointer that rests at the end of a stroke

## Context

On Android, holding the pen still at the end of a stroke turns it into a line, a
rectangle or an ellipse ([[ADR-T230-1 Android touch and pen input arbitration]]).
The rule lives in the touch router, which the mouse and the tablets of the
desktop do not pass through: there only `Z` does it. The core has no clock, and
the loop of the desktop sleeps while the pointer rests.

## Decision

1. **`shell::hold::HoldSnap`** follows the pointer events of the collector and
   tells when the pointer rested. It uses the limits of the router: 350 ms,
   within 8 px, after 12 px of travel, with the pen tool only.
2. **It does what the router does**: ends the stroke, then
   `Command::RecognizeShape`, then the pulse. So `Ctrl+Z` gives the stroke back.
3. **A stroke that is no shape goes on.** It is looked at once for each rest.
4. **The loop is woken once**, with `Platform::wake_within`. Windows has no timed
   wake, so there the loop runs until the time is over.

## Alternatives considered

- **The mouse through the touch router** — it also decides about palms, fingers
  and pinches, which a mouse has not.
- **A longer rest for the mouse** — two rules to learn. The constant is one line
  if 350 ms proves too short.
- **An option** — belongs with [[T262 Tool options on a second tap]].

## Consequences

- Somebody who stops for 350 ms at the end of a straight letter gets a line;
  one undo gives the ink back.

## Rollback plan

Revert the commits of T275.
