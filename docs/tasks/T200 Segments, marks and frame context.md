---
id: T200
title: Segments, marks and frame context
status: review
wave: 84
branch: task/T200-segments-marks-frame-context
depends_on: []
adrs: ["[[ADR-T200-1 Frame context, marks and segments]]"]
feature: "[[Diagnostics log]]"
tutorial: ""
tags: [task, diagnostics]
---

# T200 Segments, marks and frame context

## Goal

The diagnostics know the situation each frame was drawn in, and sum the
whole session into segments with frame time histograms, split by marks the
user drops and by changes of zoom band, tool, page and document size
(idea D1 of the [[Diagnostics 2 proposal]]).

## Known facts (2026-12-01)

- `Event::Frame` has the redraw kind, CPU time and shape count; nothing in
  `src/shell/diag/` records the zoom.
- The ring (4 096 records) covered 22 s to 57 s in the dumps measured;
  see the proposal's table. So sums are kept as the session runs, not
  computed from the ring.
- A record is at most 32 bytes and pushing it allocates nothing
  (ADR-T47-1).
- `Ctrl+Shift+L` is the dump chord (`DUMP_CHORD`, `app.rs`).
- [[T187 Windows ADRs and portable seams]] also edits `app.rs`,
  `diag/mod.rs` and `main.rs`: do not run the two in parallel.

## Spec

Decisions: [[ADR-T200-1 Frame context, marks and segments]] (amends
ADR-T47-1). Owner's answers: numbered marks only; zoom bands `far` under
50 %, `mid` 50 % to 200 %, `near` above 200 % (all inside the app's 5 % to
2 000 % range); dumps keep the raw records. Pure logic goes in a new
`src/shell/diag/segment.rs`; `HOLD` is 2 s, 64 buckets, 64 segments.

- **AC-1** — Every frame record carries the zoom, and a record is still at
  most 32 bytes.
  Tests (`diag/event.rs`): `record_is_at_most_32_bytes`,
  `frame_line_names_zoom_cpu_and_present`, `every_record_line_fits_96_bytes`.
- **AC-2** — Zoom bands and document size bands are pure functions with
  property tests (every finite value falls in exactly one band).
  Tests (`diag/segment.rs`): `zoom_band_every_finite_zoom_in_exactly_one_band`
  (proptest), `zoom_band_edges_follow_owner_choice`,
  `zoom_band_non_finite_is_mid`, `zoom_bands_lie_inside_app_zoom_range`,
  `size_band_every_count_in_exactly_one_band` (proptest),
  `size_band_edges_are_decades`.
- **AC-3** — A mark gets the next number, shows it on screen, writes a
  `draw.log` line with zoom, shapes, tool and page, and records an event.
  It works in every mode and changes nothing in the document.
  The chord is `Ctrl+Shift+M` (`MARK_CHORD`), caught before the editor.
  Tests: `mark_numbers_count_up_from_one`,
  `mark_writes_log_line_with_context`, `mark_records_an_event` (`diag/mod.rs`);
  `mark_chord_is_ctrl_shift_m`, `mark_chord_is_not_an_editor_command`,
  `mark_chord_is_caught_before_the_editor`,
  `mark_badge_shows_number_then_expires` (`app.rs`).
- **AC-4** — A segment ends at a mark, or when zoom band, tool, page or
  size band changes and holds for `HOLD` (2 s); shorter passes do not
  split it. The split is placed where the change began.
  Tests (`diag/segment.rs`): `segments_held_zoom_change_splits_where_it_began`,
  `segments_short_pass_does_not_split`, `segments_mark_splits_at_once`,
  `segments_reason_is_first_changed_field`.
- **AC-5** — A segment keeps its start, length, reason, context ranges,
  and per redraw kind the frame count, a fixed-bucket histogram (p50, p95
  within one bucket), the maximum and the count over 16 ms.
  Tests (`diag/segment.rs`): `segment_keeps_start_length_reason_and_ranges`,
  `segment_counts_frames_per_kind_with_max_and_over_budget`,
  `histogram_bucket_bounds_hold_the_value` (proptest),
  `histogram_percentile_lies_in_the_true_bucket` (proptest).
- **AC-6** — The list of segments is bounded; when full, the oldest are
  merged into one `earlier` row and the report says so.
  Tests: `segments_full_list_merges_oldest_into_earlier` (`segment.rs`),
  `dump_ends_with_segments_and_earlier_row` (`diag/mod.rs`).
- **AC-7** — Recording a frame allocates nothing.
  Test: `segments_recording_frames_never_grows_capacity` (`segment.rs`):
  the closed list is allocated once and keeps its capacity through
  thousands of frames and splits; segments are fixed-size values.
- **AC-8** — Frame time is recorded split into CPU work and submit plus
  present where the backend can tell them apart; the spec step states
  what each number includes. *CPU*: rendering, overlay and GPU command
  submission, as before. *Present*: the time in `Platform::next_frame`
  (swap plus the backend's wait for the next frame; both backends do the
  two in one call, so it is an upper bound). See ADR-T200-1 §2.
  Tests: `frame_line_names_zoom_cpu_and_present` (`event.rs`),
  `diag_frame_feeds_both_histograms` (`diag/mod.rs`).
- **AC-9** — Repeated tablet tool added and removed lines in `draw.log`
  are collapsed into a count.
  Test: `tablet_tool_lines_are_collapsed_into_a_count` (`diag/mod.rs`).
- **AC-10** — No typed text enters a mark or a segment.
  Test: `marks_and_segments_hold_no_typed_text` (`diag/mod.rs`).

## Out of scope

- The report file and comparison (T201), the export (T202), replay.
- Named marks (the owner chose numbered marks only).

## Files owned

- `src/shell/diag/**`
- `src/shell/app.rs`, `src/shell/recording.rs`
- `docs/features/Diagnostics log.md`, the ADRs this task writes
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T200): specify segments, marks and frame context`
- [x] tests — `test(T200): add failing tests for segments and marks`
- [x] models — `feat(T200): add segment and mark types`
- [x] behaviour — `feat(T200): record context, marks and segments`
- [x] quality — `chore(T200): pass clippy and rustfmt`
- [x] docs — `docs(T200): document marks and segments`

## Log

- 2026-12-01 — written from the Diagnostics 2 proposal (owner's request);
  `todo` until the owner gave the verdicts.
- 2026-12-01 — verdicts given: `ready`.
- 2026-12-01 — UNATTENDED CHOICE: mark chord `Ctrl+Shift+M` (free in
  `keymap.rs` for every modifier set, distinct from `DUMP_CHORD`
  `Ctrl+Shift+L`, `SNAPSHOT_CHORD` `Ctrl+Shift+S` and `SYNC_CHORD`
  `Ctrl+Shift+9`; a `Ctrl` chord types no text). Recorded in ADR-T200-1.
- 2026-12-01 — UNATTENDED CHOICE: *present* is the time in
  `Platform::next_frame` (swap plus wait), since splitting swap from wait
  needs `draw-sys`, outside the files owned; the badge wakes no frame;
  `HOLD` 2 s; size bands by decade. All in ADR-T200-1.
- 2026-12-01 — implemented in `diag/segment.rs` (new), `diag/event.rs`,
  `diag/mod.rs`, `diag/detect.rs` (the new `Mark` event in its match) and
  `app.rs`; `recording.rs` needed no change. `Record` stays within 32
  bytes (`record_is_at_most_32_bytes`). The frame record moved after
  `next_frame` (a second, uncontended lock per frame); the dump and mark
  stay before the swap, so the e2e sync order holds. `tests/no_dyn.rs`
  caught a `&dyn Display`; replaced by a generic. `scripts/check.sh`
  green.
- 2026-12-01 — for the integrator: `docs/architecture/Architecture.md`
  (not in the files owned) could name `shell::diag::segment` and the mark
  chord in the `shell::diag` row.
- 2026-12-01 — manual check left to the owner: press `Ctrl+Shift+M` in
  the running app (also while editing a text block) and see `mark 1` at
  the top, gone after 1.5 s at the next input; then `Ctrl+Shift+L` and
  read the `segments:` section at the end of the dump.
