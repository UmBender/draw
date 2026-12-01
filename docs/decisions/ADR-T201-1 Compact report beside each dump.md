---
id: ADR-T201-1
title: Compact report beside each dump
status: accepted
kind: decision
date: 2026-12-01
task: T201
builds_on: [ADR-T200-1, ADR-T47-1]
amends: []
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr]
---

# ADR-T201-1 Compact report beside each dump

## Context

A full dump is about 134 KB and most of it is pointer moves and frames. The
segments of [[ADR-T200-1 Frame context, marks and segments]] sum the whole
session; a short file of them is what a bug report needs
([[Diagnostics 2 proposal]], idea D2). The owner chose a report file beside
each dump, `draw --report A [B]` to read and compare, and a 16 KiB cap.

## Decision

1. **File.** Each dump `dump-<stamp>-<reason>.log` gets a report
   `report-<stamp>-<reason>.txt` in the same directory, written right after
   it. The name does not start with `dump-`, so nothing that lists dumps
   sees it. Pruning a dump removes its report; a report whose dump is gone
   is removed too.
2. **One form for people and machines.** The report is plain text, one
   line per fact, so the table a person reads is the form the program
   parses. It starts `draw report v1`. Lines: `version`, `build`,
   `backend`, `tablet`, `uptime <s> s`, `anomaly <name> = <n>` (only the
   ones seen), `segments <n> omitted <m>`, then per segment a `seg` line and
   one indented `kind` line per redraw kind with frames, then `worst <n>`
   and one `frame` line each. Times are milliseconds with three decimals
   (microseconds exactly); seconds for starts and lengths. Lines that start
   with `#` and blank lines are skipped.
3. **Percentiles, not histograms.** A segment row keeps p50, p95 and the
   maximum of CPU and present time, the frame count and the count over
   16 ms. The 64-bucket histograms stay in memory and in the dump's raw
   records only: they would not fit the cap.
4. **Worst frames.** The five frames with the longest CPU time among the
   ring's records, longest first, each with its time since start, kind,
   CPU and present time, shape count and zoom. They are the ring's, so they
   cover its last seconds; the segments cover the whole session.
5. **Cap.** A report is at most 16 KiB (`REPORT_CAP`). When it would be
   longer, segments are left out, fewest frames first (the oldest on a
   tie), until it fits; `omitted` counts them. The header and the worst
   frames are always kept.
6. **Parsing.** `Report::parse` returns the same value that was written
   (times to the millisecond). A wrong first line, a newer version, an
   unknown word or a bad number is an error `line <n>: <what>`; nothing
   panics.
7. **Comparing.** `draw --report A` prints A. `draw --report A B` prints A,
   then pairs the segments of A and B that share the zoom band, the size
   band and the tool, the n-th with the n-th in order, and for each redraw
   kind both have prints the change of CPU p50, p95 and maximum
   (B minus A). Segments and kinds with no partner are listed as only in A
   or only in B. The page is not part of the match: a page is a drawing,
   not a situation. The command opens no window and exits 0, or 1 with the
   problem on stderr.

## Alternatives considered

- **A separate human table and a machine block** — twice the bytes against
  a 16 KiB cap, and two forms to keep equal.
- **JSON** — no dependency allowed; hand-written text is as parseable and
  readable.
- **Histograms in the report** — up to 450 bytes per kind and metric.
- **Worst frames from the whole session** — needs a new bounded top list
  on the frame path; the ring's are enough to find a spike near a dump.

## Consequences

- Reports are small enough to paste into an issue.
- Two sessions compare without opening a dump.
- A report of a very long session loses its quietest segments, and says so.

## Rollback plan

Revert the T201 commits: `diag/report.rs`, the `--report` flag and the
pruning of reports go; dumps are unchanged.
