---
id: ADR-T276-1
title: A pen on the screen gets a small tap slop
status: accepted
kind: decision
date: 2026-12-24
task: T276
builds_on: ["[[ADR-T230-1 Android touch and pen input arbitration]]"]
amends: ["[[ADR-T34-1 Tap slop for pen tablets detected at start-up]]", "[[ADR-T35-2 Pressure as per-point width factors on pen strokes]]"]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, pen, input]
---

# ADR-T276-1 A pen on the screen gets a small tap slop

## Context

Android started in the pen mode of the desktop tablets, whose slop of 16 px
answers a tip that slips 10–40 px because the tablet is mapped to a larger
monitor. A pen on the screen moves one to one. There, 16 dp swallowed every small
mark: the dot of an "i" had to be a large ring to be drawn.

What was left was a dot with the pressure of the first contact, close to none,
so a quarter of the chosen width.

## Decision

1. **`tablet::on_screen()`** is the pen mode of Android, with a slop of
   `SCREEN_TAP_SLOP_PX = 4.0`. The desktop tablets keep 16.
2. **A dot is at least as wide as the chosen width.** A pen stroke whose points
   all lie within one width of the first has its factors raised to `1`. A hard
   press still makes a larger dot.

## Alternatives considered

- **No slop on the screen** — a trembling tap with Select would drag the shape.
- **No slop for the Pen tool everywhere** — the slip of the desktop tablets
  would turn dots into dashes.
- **The peak pressure of the tap** — a light tap stays thin at its peak too.

## Consequences

- On Android a tap that moves more than 4 dp is a drag, for every tool.
- The start of a light stroke shows at the chosen width until it leaves the dot.

## Rollback plan

Revert the commits of T276.
