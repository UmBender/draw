---
id: ADR-T281-1
title: The shell counts clicks and the gesture keeps what they select
status: accepted
kind: decision
date: 2026-12-26
task: T281
builds_on: [ADR-0003, ADR-T275-1, ADR-T278-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T281-1 The shell counts clicks and the gesture keeps what they select

## Context

A double click selects a word and a triple click a line, and a drag of the last click extends by
whole words or lines. The core has no clock, so it cannot tell a double click from two clicks.
While dragging, the word or line of the press must stay selected on both sides of it, which the
two ends of the selection alone do not say.

## Decision

- The shell counts the left presses with its clock, in `ClickRow` (`src/shell/clicks.rs`), and
  calls `Editor::set_clicks(count)` before it hands over each press. The next press of any button
  takes the count; a press without one counts as the first.
- The mouse and the touches have a `ClickRow` each, because their times come from different clocks.
- `Gesture::SelectText` also holds a `SelectBy`: characters, or words or lines with the byte index
  of the pressed character. The word or line of the press is worked out again at each move.
- The snapshot adds `word <at>` or `line <at>` to the `select-text` record, and nothing for
  characters, so the records of earlier builds stay valid. The pending count is not saved.

## Alternatives considered

- **A count in `InputEvent::PointerDown`** — every place that builds a press would have to give one.
- **A new `InputEvent`** — every module that matches all events would need a case for something
  that only an open text uses.
- **The range of the first word in the gesture** — it can end up outside the text when a key
  changes the text during the drag. One index is snapped back to the text when it is used.

## Consequences

A recording of input events does not hold the count: replayed, a double click is two clicks. The
touch task (T282) uses the same count for its double tap.

## Rollback plan

Revert the T281 commits. A snapshot taken while dragging by words or lines would then need the
last two tokens of `select-text` removed by hand.
