---
id: ADR-T282-1
title: The shell grabs an end of the text selection
status: accepted
kind: decision
date: 2026-12-26
task: T282
builds_on: [ADR-0003, ADR-T278-1, ADR-T281-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T282-1 The shell grabs an end of the text selection

## Context

A handle drags either end of a selection. The core only moves the caret end.

## Decision

`Editor::grab_text_end(end)` puts the caret at that end and starts the drag that selects by
characters. The shell owns the handles and the bar, and sends the moves and the release.

## Alternatives considered

- **A press with `Shift`** — it always keeps the fixed end, so one handle could not move.

## Consequences

Crossing the ends needs no code of its own. A recording of input events does not hold the grab.

## Rollback plan

Revert the T282 commits.
