---
id: ADR-T277-1
title: Another app can bring its own Android entry
status: accepted
kind: decision
date: 2026-12-26
task: T277
builds_on: [ADR-T132-1, ADR-T229-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T277-1 Another app can bring its own Android entry

## Context

`draw-sys` calls `__draw_android_main` once the first surface is ready, and the `draw` crate
always defines it. An app that depends on `draw` for its renderer, font and input would define
the same symbol, and the link would fail.

## Decision

The feature `library` leaves `__draw_android_main` out. It is off by default. The other app turns
it on and defines the function itself.

## Alternatives considered

- **Move the drawing helpers to a new crate** — cleaner, but it touches most of `shell` and is
  not needed to start. It can come later without changing this decision.
- **Copy the code into the other app** — every fix would be made twice.

## Consequences

The public items of `shell` are used from outside, with no promise of stability: the other app
pins a revision and updates by hand.

## Rollback plan

Remove the feature and the `cfg`. Nothing else depends on it here.
