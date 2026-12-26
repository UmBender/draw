---
id: ADR-T278-1
title: The selection of an open text is a fixed end beside the caret
status: accepted
kind: decision
date: 2026-12-26
task: T278
builds_on: [ADR-T29-2, ADR-T31-1, ADR-T74-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T278-1 The selection of an open text is a fixed end beside the caret

## Context

An open text has one caret. Selecting needs a range, a drag that reaches no tool, a band under
the glyphs, and snapshots of earlier builds that still load.

## Decision

- `TextEdit` keeps a second byte index, `fixed`, beside `caret`. The selection is what lies
  between them; when they are equal there is none. There is no separate "selecting" state.
- A left press inside the open text starts its own gesture, `Gesture::SelectText(Press)`. It has
  no tool, so no tool sees the drag. From outside it is `ActiveGesture::Tool(Tool::Text)`. Being
  a press, it yields to the barrel button of a pen like every tool press.
- Closing the text by any means ends that gesture. Cancelling the gesture (a second finger)
  keeps the text open and what was selected so far.
- The snapshot writes `fixed` at the end of the `text` record, only when something is selected.
  A record without it has no selection. The gesture is written as `select-text <button> <fresh>`.
- The band is the marquee fill colour with two opacities: a stronger one on the canvas, and the
  one of the marquee on a filled shape, where the glyphs are dark.

## Alternatives considered

- **`Option<Range>` beside the caret** — it can disagree with the caret, and does not say which
  end moves.
- **A flag in the text tool instead of a gesture** — the rest of the app asks for the active
  gesture to hold autosave and to cancel on a second finger; a flag would be forgotten there.
- **Reusing `Gesture::Text`** — it sends its moves to the text tool, and the Select tool can have
  an open text too.

## Consequences

Cut, copy, clicks and touch (T279, T281, T282) use the same two indices. Every change of the
caret must say whether it extends; one method, `TextEdit::go`, does it for the keys. An earlier
build cannot read a snapshot taken with a selection.

## Rollback plan

Revert the T278 commits. Snapshots with a selection would then need the last token of `text`
removed by hand.
