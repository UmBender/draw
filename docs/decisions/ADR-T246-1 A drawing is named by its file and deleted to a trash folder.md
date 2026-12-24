---
id: ADR-T246-1
title: A drawing is named by its file and deleted to a trash folder
status: accepted
kind: decision        # decision | rollback
date: 2026-12-23
task: T246
builds_on: [ADR-T240-1, ADR-T108-1]
amends: [ADR-T240-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, android, storage]
---

# ADR-T246-1 A drawing is named by its file and deleted to a trash folder

## Context

The tablet interface gets a list of drawings ([[T247 Drawings screen]]). It
needs a name for each one, a safe delete, and a list that stays fast with many
large files. [[ADR-T240-1 The open drawing is always in a file]] named new
files `draw-<date>-<time>.draw`, which says little in a list.

## Decision

1. The name of a drawing is its file name without `.draw`. There is no index
   and no name inside the file.
2. With the tablet interface a new drawing is called `Drawing 22 Dec`, then
   `Drawing 22 Dec (2)`. This replaces `file::default_path` in point 1 of
   ADR-T240-1; the desktop `Ctrl+S` keeps `draw-<date>-<time>.draw`.
3. Names lose what a file name cannot have, and are limited to 80 characters
   and 200 bytes, so the temporary file of a save still fits in 255 bytes.
4. Deleting renames the file to `<files folder>/.trash/<unix seconds> <name>.draw`.
   The seconds are the time of the delete. At start, files deleted more than
   30 days ago are removed; a file without a time in its name is left alone.
5. The list reads the first 4 KiB of each file: header, version and page count.
   Damage further in is found when the drawing is opened.

## Alternatives considered

- **An index file with names and dates** — it can disagree with the folder,
  and files copied from a computer would not be in it.
- **The date of the trashed file as the time of the delete** — an old drawing
  would be removed at the next start, or, with the date changed on delete, an
  undo would move it to the top of the list.
- **Parsing every file for the list** — finds all damage, but its cost grows
  with the drawings and with the images they will hold.

## Consequences

- Drawings can be renamed, copied and backed up with any file manager.
- A file cut short after its head is listed as good and refused when opened.
- The day in the name is in UTC, as in the other file names of draw: std has no
  time zones and [[ADR-0014 Minimal dependencies and no unsafe]] adds no crate.

## Rollback plan

Revert the T246 commits. The files stay normal `.draw` files; those in `.trash`
can be moved back by hand.
