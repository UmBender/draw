---
id: ADR-T263-1
title: Finger hold timer
status: accepted
kind: decision
date: 2026-12-30
task: T263
builds_on: [ADR-T230-1, ADR-T275-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T263-1 Finger hold timer

## Context

A finger that rests 500 ms opens the canvas menu. A still finger sends no
samples, so the time cannot come from them alone. A resting hand must never
open the menu.

## Decision

The touch router stays pure: it gives a deadline in touch time and decides
which finger may still open the menu. The shell remembers the time of the last
sample and when it read it, turns the deadline into a wait and joins it to the
other waits of the loop. The loop wakes once. The shell also says whether
something open forbids the menu; only then is a started dot cancelled.

## Alternatives considered

- **`schedule_update` every frame, as the pen hold does** — it keeps the loop
  awake for the whole hold.
- **Open the menu when the finger lifts** — no timer, but no sign that the
  hold was long enough.

## Consequences

A hold costs one wake-up. The router and the wait are tested without a clock.

## Rollback plan

Revert the commits of T263; no file format and no setting depends on it.
