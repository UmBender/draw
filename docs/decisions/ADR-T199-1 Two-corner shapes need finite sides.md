---
id: ADR-T199-1
title: Two-corner shapes need finite sides
status: accepted
kind: decision
date: 2026-12-01
task: T199
builds_on: []
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T199-1 Two-corner shapes need finite sides

## Context

Two finite `f32` corners can be further apart than an `f32` holds. The
side `b - a` is then infinite, and arithmetic on it (`-inf * 0`,
`inf - inf`) gives `NaN`: a text edit opened in a cell of such a grid
held a `NaN` frame, so the editor was not equal to its own clone.
Resizing already refuses such a result; creation and loading did not.

## Decision

`Shape::is_finite` also requires finite sides of a line, arrow,
rectangle, ellipse and grid, and finite bounds of a grid (its index band
reaches past the corners). Every caller therefore refuses such a shape:
the tools commit nothing, the document rejects the edit and the snapshot
reader rejects the text.

## Alternatives considered

- **Guard only the text tool** — leaves the other users of the cell and
  frame arithmetic exposed.
- **Overflow-safe arithmetic everywhere** — many call sites, to support
  shapes about `1e38` units wide that nobody draws on purpose.
- **Limit camera panning** — changes the camera's contract and does not
  cover files.

## Consequences

A `.draw` or `.snap` text holding such a shape, which opened before, is
now an error naming its line. Only extreme pans could have written one.

## Rollback plan

Revert the behaviour commit of T199 and record a rollback ADR.
