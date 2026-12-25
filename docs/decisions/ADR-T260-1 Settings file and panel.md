---
id: ADR-T260-1
title: Settings file and panel
status: accepted
kind: decision
date: 2026-12-25
task: T260
builds_on: [ADR-0014, ADR-T231-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T260-1 Settings file and panel

## Context

Five choices of the tablet interface (what a finger does, dock position,
writing hand, anti-tremor, dots) are lost when draw closes. Three of them are
one-word buttons in a view of the command palette. The other two live in the
editor and are also changed from other places.

## Decision

- The values stay where they are, in `TabletShell` and `Editor`. `Settings` is
  a copy read from them once per loop turn and compared with the values last
  kept, so a change made anywhere is saved.
- They are kept in the file `settings` of the state folder, one `key value`
  pair per line, written to a temporary file and renamed.
- Unknown keys are ignored. One bad line or value makes the file damaged: all
  settings are the defaults, and the file stays until a setting changes.
- The file is read after the drawing or snapshot is restored, and only with
  the tablet interface.
- A panel of its own, `shell::settings`, replaces the settings view of the
  command palette, which is removed.

## Alternatives considered

- **A setter call at each place that changes a value** — easy to forget one.
- **JSON or TOML** — needs a crate or a parser for five values.
- **Keep the good lines of a damaged file** — a mix of kept and default values
  is harder to explain than the defaults.
- **Keep the values in the drawing** — they belong to the person and the
  device, not to a drawing.

## Consequences

A new setting is one field, one key and one row of the panel. A key written by
a newer version is lost when an older one saves. A failed write is logged, and
tried again only at the next change.

## Rollback plan

Revert the commits of T260: the palette gets its settings view back, and the
file `settings` is left unused.
