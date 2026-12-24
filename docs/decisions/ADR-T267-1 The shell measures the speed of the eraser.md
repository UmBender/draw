---
id: ADR-T267-1
title: The shell measures the speed of the eraser
status: accepted
kind: decision
date: 2026-12-24
task: T267
builds_on: [ADR-0003, ADR-0006, ADR-T08-1, ADR-T21-2, ADR-T230-1]
amends: [ADR-T230-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, eraser, ui]
---

# ADR-T267-1 The shell measures the speed of the eraser

## Context

The eraser reached 6 px around the pointer, always. Its area must follow the speed of
the hand and be visible. A speed needs a clock, and the core reads none; the pointer
events carry no time.

## Decision

1. **The core keeps the radius, the shell keeps the clock.** The radius is part of the
   eraser's gesture state. Once per turn, after the events, the shell measures how far
   the pointer went and in what time, and sets the radius with the pure function
   `eraser::next_radius`.
2. **What is drawn is what erases.** The radius set in a turn is drawn in its frame and
   used by the events of the next one.
3. **From 6 to 40 screen pixels**, in proportion to the speed between 200 and 1500 px/s.
   It grows quickly (60 ms) and shrinks slowly (250 ms), so it does not flicker.
4. **A press starts at 6 px**, and a drag that clears fills stays there.
5. **More turns only while the circle is larger than 6 px**, so that it shrinks under a
   pointer at rest; after that the app sleeps again.
6. The radius is not in snapshots: a gesture that is loaded goes on at 6 px.

## Alternatives considered

- **Size from the distance between two events** — needs no clock, but depends on the
  event rate of the device: a pen at 240 Hz would get a small eraser.
- **A time in every pointer event** — changes every backend, the snapshots and the
  tests, for one tool.

## Consequences

- The size lags the hand by one frame.
- Without the shell (tests, replays) the eraser is as before.

## Rollback plan

Revert the T267 commits. No file format changes.
