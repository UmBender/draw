---
id: T201
title: Compact diagnostics report
status: todo
wave: 85
branch: task/T201-compact-diagnostics-report
depends_on: [T200]
adrs: []
feature: "[[Diagnostics log]]"
tutorial: ""
tags: [task, diagnostics]
---

# T201 Compact diagnostics report

## Goal

Every dump comes with a report of a few dozen lines that sums the whole
session by segment, and two reports can be compared
(idea D2 of the [[Diagnostics 2 proposal]]).

## Known facts (2026-12-01)

- A full dump is about 134 KB; 77 % to 93 % of the lines of the dumps
  measured are pointer moves and frames.
- At most 5 dumps are kept (`MAX_DUMPS`); reports follow their dumps.

## Spec

Draft; the spec step fixes the layout, from the illustration of the
proposal.

- **AC-1** — A dump writes a report beside it: a header (version, build,
  backend, tablet, uptime, anomaly counts), one row per segment and redraw
  kind, and the five worst frames with their context.
- **AC-2** — A report of a full segment list stays under a stated size,
  proposed 16 KiB; rows of kinds with no frames are left out.
- **AC-3** — Pruning a dump removes its report.
- **AC-4** — The report holds a versioned machine-readable form that
  parses back to the same segments; a bad or newer file is an error naming
  the line, never a panic.
- **AC-5** — `draw --report A` prints the table; `draw --report A B` also
  prints, per matching segment (same zoom band, size band, tool and kind,
  in order), the change of p50, p95 and maximum, and lists the unmatched
  ones. It opens no window.
- **AC-6** — The feature note says what to attach to a bug report: the
  report first, the dump only for input bugs.

## Out of scope

- Statistical significance of differences; the export (T202).

## Files owned

- `src/shell/diag/**`, `src/shell/options.rs`, `src/main.rs`
- `tests/options.rs`
- `docs/features/Diagnostics log.md`, the ADRs this task writes
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T201): specify the compact report`
- [ ] tests — `test(T201): add failing tests for the report`
- [ ] models — `feat(T201): add the report types`
- [ ] behaviour — `feat(T201): write, print and compare reports`
- [ ] quality — `chore(T201): pass clippy and rustfmt`
- [ ] docs — `docs(T201): document the report`

## Log

- 2026-12-01 — written from the Diagnostics 2 proposal.
