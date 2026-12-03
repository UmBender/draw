---
id: T201
title: Compact diagnostics report
status: review
wave: 85
branch: task/T201-compact-diagnostics-report
depends_on: [T200]
adrs: [ADR-T201-1]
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

Layout and rules: [[ADR-T201-1 Compact report beside each dump]]. The code
is `src/shell/diag/report.rs` (module `report`).

- **AC-1** — A dump writes `report-<stamp>-<reason>.txt` beside it: a
  header (version, build, backend, tablet, uptime, anomaly counts), one row
  per segment and redraw kind, and the five worst frames with their
  context. Tests: `report_build_holds_header_segments_and_worst_frames`,
  `report_worst_frames_are_the_longest_first`,
  `dump_writes_a_report_beside_it`.
- **AC-2** — A report of a full segment list stays under 16 KiB
  (`REPORT_CAP`); rows of kinds with no frames are left out. Tests:
  `report_of_full_segment_list_fits_the_cap`,
  `report_leaves_out_kinds_without_frames`.
- **AC-3** — Pruning a dump removes its report. Test:
  `prune_dumps_removes_the_report_of_a_pruned_dump`,
  `report_name_follows_the_dump_name`.
- **AC-4** — The report is versioned text that parses back to the same
  value; a bad or newer file is an error naming the line, never a panic.
  Tests: `report_parse_returns_what_was_rendered`,
  `report_parse_names_the_bad_line`, `report_parse_refuses_a_newer_version`,
  `report_parse_of_any_text_never_panics` (proptest).
- **AC-5** — `draw --report A` prints the table; `draw --report A B` also
  prints, per matching segment (same zoom band, size band, tool and kind,
  in order), the change of p50, p95 and maximum, and lists the unmatched
  ones. It opens no window. Tests: `compare_pairs_segments_in_order`,
  `compare_prints_signed_changes`, `compare_lists_unmatched_segments`,
  `report_flag_takes_one_or_two_files`, `report_flag_refuses_no_file`,
  `report_flag_refuses_three_files` (in `tests/options.rs`),
  `show_prints_one_file_and_compares_two`.
- **AC-6** — The feature note says what to attach to a bug report: the
  report first, the dump only for input bugs. Checked by review.

## Out of scope

- Statistical significance of differences; the export (T202).

## Files owned

- `src/shell/diag/**`, `src/shell/options.rs`, `src/main.rs`
- `tests/options.rs`
- `docs/features/Diagnostics log.md`, the ADRs this task writes
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T201): specify the compact report`
- [x] tests — `test(T201): add failing tests for the report`
- [x] models — `feat(T201): add the report types`
- [x] behaviour — `feat(T201): write, print and compare reports`
- [x] quality — `chore(T201): pass clippy and rustfmt`
- [x] docs — `docs(T201): document the report`

## Log

- 2026-12-01 — written from the Diagnostics 2 proposal.
- 2026-12-01 — implemented in the batch run; branched from
  `task/T200-segments-marks-frame-context`. ADR-T201-1 fixes the layout.
  `scripts/check.sh` green.
  - The report is `report-<stamp>-<reason>.txt`, not a `dump-*` name, so
    nothing that lists dumps sees it.
  - `Parsed` got `#[allow(clippy::large_enum_variant)]`: `Options` grew
    past the lint's limit with the report paths.
  - No tutorial: the task has none (`tutorial: ""`).
  - Checked by review only: the worst frames come from the ring, so they
    cover its last seconds (said in the feature note).
