---
id: ADR-T261-1
title: The clipboard is described first and read on paste
status: accepted
kind: decision
date: 2026-12-25
task: T261
builds_on: [ADR-0014, ADR-T242-1, ADR-T258-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T261-1 The clipboard is described first and read on paste

## Context

On Android draw keeps copied text and images in memory, so nothing passes
between draw and the other apps. Android shows a notice each time an app reads
the content of a clip that another app wrote. The description of the clip
(kinds, label, time) can be read without that notice.

The editor has its own clipboard of shapes. With two clipboards, *Paste* needs
a rule that says which one is newer.

## Decision

- `Platform::clip_info` gives a `ClipInfo`: the kind of the clip, whether draw
  wrote it for copied shapes (`own`), and its time stamp. It uses only the
  description. Its default is `None`, which means "no such clipboard": with
  `None` the shell does what it did before, so Linux and Windows do not change.
- The content is read in two places only: `Platform::clipboard_text`, and an
  image request with the source `Clipboard`. Both run only after *Paste*.
- The editor reports `Effect::Copied` when *Copy* or *Cut* took shapes. The
  shell then writes the text of the copied text shapes, if there is any, and
  remembers the stamp of the clip that is there now. At *Paste*, the same stamp
  means that nothing newer was copied elsewhere, so the shapes are pasted. No
  clock is compared.
- The label `draw` marks the clip of copied shapes. It decides after a restart,
  when the remembered stamp is gone but the shapes came back with the session.
- A pasted image is one more source of the image bridge, and *Copy image* is
  one more target of the file bridge. Reading, rotation, size limits, the
  private provider and the error messages are the ones that exist.
- Java gives the description as one line, `kind own stamp`, which Rust parses.
  JNI needs one new function, `CallObjectMethodA`.

## Alternatives considered

- **Read the clip when the Insert menu opens**, to show its text there. Android
  would show its notice before anyone asked to paste.
- **Compare the time of the clip with the time of the copy.** It needs a clock
  that both sides share, and a change of the hour breaks it.
- **Write the shapes to the clip in a format of draw.** More code and a second
  copy of the shapes, with no criterion that asks for it.
- **A listener for clipboard changes.** Android calls it only while the app has
  the focus, so the stamp would still be needed.

## Consequences

- The Insert menu names the kind of the clip, not its words.
- A clip that arrives while the menu is open changes the row only when the menu
  opens again. *Paste* itself always looks at the clip of that moment.
- Only a tablet proves the notice and the exchange with other apps.
