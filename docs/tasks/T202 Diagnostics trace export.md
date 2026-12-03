---
id: T202
title: Diagnostics trace export
status: review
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

Decisions: the command is `draw --trace-export DUMP OUT.json` (exactly two
files); the export **parses the dump text** (no second file is written
beside each dump, so the dump format and the recorder do not change). The
code lives in `src/shell/diag/trace.rs`. A frame slice starts at its record
time minus its CPU time (the record is made when the frame ends), clamped
at 0, and lasts the CPU time; the present time is an argument. Zoom is
the dump's whole percent.

- **AC-1** — Frames are slices with their duration; zoom and shape count
  are counter tracks; marks, anomalies and segment starts are instants.
  Tests: `frame_becomes_complete_event_with_duration`,
  `zoom_and_shapes_become_counter_events`,
  `marks_anomalies_and_segment_starts_become_instants`.
- **AC-2** — The JSON is valid and escapes every string; no new
  dependency. Tests: `json_string_escapes_quotes_backslashes_and_controls`,
  `export_is_balanced_json_with_trace_events`,
  `dump_without_header_is_refused`, `malformed_frame_line_names_its_line`.
- **AC-3** — The export holds nothing a dump does not. Tests:
  `export_of_real_dump_text_has_one_slice_per_frame_record` (a dump written
  by the recorder), `typed_text_stays_hidden_in_the_export`.
- **AC-4** — The command opens no window and sends nothing anywhere.
  Tests (`tests/options.rs`): `trace_export_flag_takes_dump_and_output`,
  `trace_export_flag_refuses_missing_or_extra_files`; `main.rs` runs it
  before any window code, like `--report`.

Manual check: open an export in the Perfetto interface; the tracks show.

## Out of scope

- Perfetto's protobuf format, live tracing.

## Files owned

- `src/shell/diag/**`, `src/shell/options.rs`, `src/main.rs`
- `tests/options.rs`
- `docs/features/Diagnostics log.md`
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T202): specify the trace export`
- [x] tests — `test(T202): add failing tests for the trace export`
- [x] models — `feat(T202): add the trace types`
- [x] behaviour — `feat(T202): export a dump as a Chrome JSON trace`
- [x] quality — `chore(T202): pass clippy and rustfmt`
- [x] docs — `docs(T202): document the export`

## Log

- 2026-12-01 — written from the Diagnostics 2 proposal.
- 2026-12-01 — UNATTENDED CHOICE: parse the dump text instead of writing
  JSON beside it; command `--trace-export DUMP OUT.json`; frame slice
  starts at record time minus CPU time. Spec committed.
- 2026-12-01 — implemented in `src/shell/diag/trace.rs`; `scripts/check.sh`
  green. Owner must check by hand: open an export in the Perfetto web
  interface (the tracks show). No tutorial (task has none).
