---
id: T202
title: Diagnostics trace export
status: todo
wave: 86
branch: task/T202-diagnostics-trace-export
depends_on: [T201]
adrs: []
feature: "[[Diagnostics log]]"
tutorial: ""
tags: [task, diagnostics]
---

# T202 Diagnostics trace export

## Goal

The records of a dump can be turned into a Chrome JSON trace that the
Perfetto interface opens as a timeline
(idea D3 of the [[Diagnostics 2 proposal]]).

## Known facts (2026-12-01)

- Perfetto's documentation says it opens the Chrome JSON trace format:
  frames as complete events, counters and instants.
- Today a dump is human text only; the spec step decides between parsing
  it and writing the JSON beside the dump.
- It depends on T201 because both edit the options and `main.rs`.

## Spec

Draft; the spec step names the final tests.

- **AC-1** — Frames are slices with their duration; zoom and shape count
  are counter tracks; marks, anomalies and segment starts are instants.
- **AC-2** — The JSON is valid and escapes every string; no new
  dependency.
- **AC-3** — The export holds nothing a dump does not.
- **AC-4** — The command opens no window and sends nothing anywhere.

Manual check: open an export in the Perfetto interface; the tracks show.

## Out of scope

- Perfetto's protobuf format, live tracing.

## Files owned

- `src/shell/diag/**`, `src/shell/options.rs`, `src/main.rs`
- `tests/options.rs`
- `docs/features/Diagnostics log.md`
- this note

## Subtasks (one commit each)

- [ ] spec — `docs(T202): specify the trace export`
- [ ] tests — `test(T202): add failing tests for the trace export`
- [ ] models — `feat(T202): add the trace types`
- [ ] behaviour — `feat(T202): export a dump as a Chrome JSON trace`
- [ ] quality — `chore(T202): pass clippy and rustfmt`
- [ ] docs — `docs(T202): document the export`

## Log

- 2026-12-01 — written from the Diagnostics 2 proposal.
