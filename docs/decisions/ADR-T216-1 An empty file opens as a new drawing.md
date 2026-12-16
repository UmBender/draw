---
id: ADR-T216-1
title: An empty file opens as a new drawing
status: accepted
kind: decision
date: 2026-12-16
task: T216
builds_on: []
amends: ["[[ADR-T108-1 The draw file format and its promise]]"]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T216-1 An empty file opens as a new drawing

## Context

`draw x.draw` refuses an empty `x.draw` as damaged (ADR-T108-1), and
`Ctrl+S` then writes a new file somewhere else. The owner expects what
`vim` does: an empty file is a new one, and saving writes to it. With
`--detach` the refusal is not even seen, because the copy has no terminal.

## Decision

- A file with no bytes, or with only whitespace, opens as a blank canvas
  and is the save target. Opening it does not change it.
- The rule belongs to opening a file (`src/shell/file.rs`). The format
  does not change: `DocFile::parse` still refuses text without a header.
- Damaged, truncated, newer and binary files are refused as before and
  are never the save target.
- With `--detach` (or `-d`), the file is checked before the copy starts.
  A refused file or a missing parent folder prints the reason and exits
  `1`.

## Alternatives considered

- **Accept empty text in `DocFile::parse`**: every reader of the format
  would take a truncated file of 0 bytes as valid.
- **Let the detached copy keep stderr**: it ties the copy to the terminal
  that `--detach` is meant to release.
- **Create the file when it is opened**: the owner wants nothing on disk
  before the first save.

## Consequences

A drawing cut to 0 bytes by something else opens blank with no error, and
`Ctrl+S` writes over it; there was nothing left in it to lose. With
`--detach` the file is read twice, once by each process.

## Rollback plan

Revert the behaviour commit of T216 and write an ADR that reverts this
one. Saved files are not affected.
