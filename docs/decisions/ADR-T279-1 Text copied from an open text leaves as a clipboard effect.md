---
id: ADR-T279-1
title: Text copied from an open text leaves as a clipboard effect
status: accepted
kind: decision
date: 2026-12-26
task: T279
builds_on: [ADR-0003, ADR-T83-1, ADR-T134-1, ADR-T278-1]
amends: [ADR-T261-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T279-1 Text copied from an open text leaves as a clipboard effect

## Context

`Ctrl+C` and `Ctrl+X` in an open text must reach the system clipboard, which only the shell has.
`Effect::Copied` means "shapes were copied" and carries nothing. `Effect::Clipboard` with
`ClipboardOp::Write(String)` exists since T134 and nothing sends it.

On Android every text that draw writes has the label `draw` (`ClipInfo::own`), which
[[ADR-T261-1 The clipboard is described first and read on paste]] reads as "copied shapes". A text
copied from a block after some shapes would paste those older shapes.

## Decision

- The core answers the two keys with `Effect::Clipboard(ClipboardOp::Write(text))`, on every
  platform. The text is the source as typed, not cleaned. The copied shapes stay as they are.
- The shell writes it right after the event that asked, not at the end of the frame, so a
  `Ctrl+V` in the same frame reads the new text.
- The shell remembers the stamp of that clip (`TabletUiState::text_stamp`). A clip with this stamp
  does not count as `own`, so *Paste* gives the text. Shapes copied later win again through
  `copied_stamp`.

## Alternatives considered

- **`Effect::Copied` and a getter for the text** — the text would have to be kept in the core, and
  the shell could not tell a copy of shapes from a copy of text.
- **Forget the copied shapes when a text is copied** — on Linux and Windows `Ctrl+V` would then
  stop pasting shapes that it pastes today.
- **Another label in the Android clip** — it also works after a restart, but it changes the
  platform trait and the Java side for a rare case.

## Consequences

After a restart of the Android app the stamp is gone. If the session still has copied shapes and
the clip is a text copied from a block, *Paste* with no text open gives the shapes. In an open text
it always gives the text.

## Rollback plan

Revert the T279 commits. `Effect::Clipboard` is again unused and the two keys do nothing.
