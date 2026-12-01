---
title: Diagnostics 2 proposal
task: "[[T200 Segments, marks and frame context]]"
date: 2026-12-01
status: decided
tags: [proposal]
---

# Diagnostics 2 proposal

How the diagnostics of [[Diagnostics log]] become practical to follow: small
to hand to a person or a coding agent, with the place of each change of
situation (zoom, document size, tool) marked, and comparable between two
builds. Asked by the owner on 2026-12-01, to be done before the larger
tasks (Windows, Vulkan).

## What is wrong today (measured 2026-12-01, the owner's state folder)

| Finding | Number |
|---------|--------|
| A full dump of 4 096 records | 134 KB, 4 105 lines |
| Lines that are pointer moves or frames, four dumps | 77 % to 93 % |
| Time a dump covers, four dumps | 22 s to 57 s |
| Zoom in a record | none: a frame has its kind, CPU time and shape count |
| `draw.log` lines that only say a tablet tool came or went | 538 of 1 438 |
| `--frame-times` | stderr only, not part of the log or a dump |

So the useful signal is thin, the ring forgets within a minute, and
"it got slow when I zoomed out" cannot be found in the data. A percentile
or a comparison has to be computed by hand from the lines.

The dumps measured are from versions 1.6.0 and before 2.0.2.

## How larger software does it

| Practice | Where | What draw takes |
|----------|-------|-----------------|
| Named instant and duration **markers** set by the program or the developer | [User Timing marks and measures](https://developer.mozilla.org/en-US/docs/Web/API/Performance_API/User_timing), shown by the [Firefox Profiler](https://firefox-source-docs.mozilla.org/tools/profiler/instrumenting-javascript.html) | Marks, and the stretch between two marks as a unit |
| **Events in a column** beside per-frame data, then a report tool over the capture | [Unreal CSV Profiler](https://docs.unrealengine.com/4.27/TestingAndOptimization/PerformanceAndProfiling/CSVProfiler) and PerfReportTool | Context travels with the numbers; reports are made from captures |
| Rolling recording, dumped on demand, read through **summaries and views** instead of raw events | [JDK Flight Recorder](https://openjdk.org/jeps/328), [`jfr summary` and `jfr view`](https://docs.oracle.com/en/java/javase/21/docs/specs/man/jfr.html) | Keep the ring; add a summary as the first thing read |
| **One wide line per unit of work** instead of many narrow ones | [Stripe canonical log lines](https://stripe.com/blog/canonical-log-lines) | One line per segment with all its context |
| **Percentiles**, not averages, for frame time | [Android frame rate guidance](https://developer.android.com/games/optimize/framerate) (P90, P99) | p50, p95 and the maximum per segment |
| A standard **trace format** and an existing viewer, queryable | Chrome JSON trace opened by [Perfetto](https://perfetto.dev/docs/getting-started/other-formats), SQL through trace processor | An export, instead of our own viewer |
| Frame delimiters, messages, plots and **comparing two captures** | [Tracy](https://github.com/wolfpld/tracy) | Comparing two reports |
| Group repeated lines by template and count them before a model reads them | Drain-style deduplication, e.g. [LogsLop](https://rocm.blogs.amd.com/software-tools-optimization/logslop/README.html) | Collapse repeats; our events are typed, so no parser is needed |
| Starting **snapshot plus recorded inputs**, replayed with a determinism check | [Box3D recordings](https://raw.githubusercontent.com/Suvitruf/box3d-unity/dev/Documentation~/determinism-and-replay.md) | Later: replay, see D4 |

Limits of this research: web search summaries, not a full reading of each
manual. The Tracy and Unreal pages gave little detail on comparing
captures.

## Limits every idea is measured against

- The redraw budgets of [[ADR-T24-5 Redraw budgets]]; recording allocates
  nothing and makes no system call per event ([[ADR-T47-1 Flight recorder and capped session log]]).
- Typed text is never recorded (same ADR).
- No new dependency ([[ADR-0014 Minimal dependencies and no unsafe]]):
  JSON and tables are written by hand.
- Disk use stays bounded.

## How the ideas are scored

- **Value** 1–5 for whoever debugs draw.
- **Cost** = size (S 1, M 2, L 4) + risk to the project's goal (low 0,
  medium 1, high 2).
- **Score** = value ÷ cost.

## Ranking

The owner fills *Verdict* with `accepted`, `later` or `rejected`.

| # | Idea | Value | Size | Risk | Cost | Score | Verdict |
|---|------|-------|------|------|------|-------|---------|
| 1 | D1 Segments, marks and frame context | 5 | M | low | 2 | 2.50 | accepted |
| 2 | D2 Compact report and comparison | 5 | M | low | 2 | 2.50 | accepted |
| 3 | D3 Trace export for Perfetto | 3 | S | low | 1 | 3.00 | accepted |
| 4 | D4 Opt-in input record and replay | 4 | L | high | 6 | 0.67 | later |

## Recommended short list

D1, D2, then D3. D3 scores highest only because it is small: it needs
D1's context to be worth opening, and D2 answers more questions. D4
later.

## Decisions for the owner

1. **Marking.** A chord that drops a numbered mark (`mark 3`), with no
   typing, plus automatic segment boundaries. Named marks would need a
   text prompt. Proposed: numbered only; you say what each meant when you
   report.
2. **Zoom bands.** Proposed: `far` below 50 %, `mid` from 50 % to 200 %,
   `near` above 200 %. The spec checks them against the app's zoom range.
3. **Old detail.** Proposed: dumps keep the raw records (still useful for
   input bugs such as doubled keys), and the report is a second, small
   file written beside each dump.
4. **Replay and privacy (D4).** Replay needs typed characters. Proposed:
   postpone; if built, only in a session started with an explicit flag,
   with a visible indicator.

## Owner's answers (2026-12-01)

The owner found the proposal adequate: D1 to D3 accepted, D4 later, and
decisions 1 to 4 as proposed (numbered marks only; bands `far` under
50 %, `mid` to 200 %, `near` above; full dumps kept with a report beside
them; any later replay only behind an explicit flag with an indicator).

## Ideas

## Capture

### D1 Segments, marks and frame context

- **Value** — 5. Without context in the data nothing else can answer
  "where did it get slow".
- **Problem** — Frames carry no zoom, and the ring forgets in under a
  minute.
- **In use** — A mark chord shows the mark's number. A segment ends at a
  mark, or when the zoom band, tool, page or document size band changes
  and stays changed (short passes through a band do not split).
- **Size** — M. Each open segment keeps counters and a fixed-size
  histogram of frame times per redraw kind; a closed one goes to a
  bounded list. It covers the whole session whatever the ring forgot.
  Frame records gain the zoom; frame time is split into CPU work and
  submit/present, to the extent the two backends allow. Tablet tool
  lines in `draw.log` are collapsed.
- **Cost** — Start-up: none; frame time: a few increments; binary: small.
- **Risk** — Low. The record must stay within 32 bytes.
- **Extends** — `[[Diagnostics log#Limits]]`.
- **Dependency** — None.
- **Budgets** — None at risk; a test pins the record size and no
  allocation per frame.

## Reading

### D2 Compact report and comparison

- **Value** — 5. This is what gets pasted: tens of lines.
- **Problem** — 4 000 lines to answer one question, and tokens spent on
  repetition.
- **In use** — A `report-*.txt` beside every dump (and so on the dump
  chord). `draw --report A.txt B.txt` prints the difference per matching
  segment. Illustration, invented numbers:

```text
draw report  2.1.0 build 1a2b3c  x11  pen  4m12s  anomalies 0
seg  from    dur   why        zoom      shapes  tool  kind   frames   p50   p95   max  >16ms
  1  0:00    41s   start      mid 100%  0-120   pen   append    1830   1.1   2.0   9.4      0
  2  0:41    22s   zoom       far 25%   120     pen   full       210  18.2  31.0  75.1    142
  3  1:03    35s   mark 1     far 25%   5120    sel   moved      640   6.0   9.8  90.9      7
worst frames: 90.9 ms seg 3 at 1:19 (moved, 5120 shapes, zoom 25%)
```

- **Size** — M. A machine-readable form of the segments in the file, a
  renderer and a comparison.
- **Cost** — Only when written or asked for.
- **Risk** — Low.
- **Extends** — The dump of [[Diagnostics log]].
- **Dependency** — None.
- **Budgets** — None at risk.

### D3 Trace export for Perfetto

- **Value** — 3. A timeline to look at when the table is not enough.
- **Problem** — Seeing order and overlap in text is slow.
- **In use** — `draw --trace-export DUMP OUT.json`, opened in the Perfetto
  interface: frames as slices, zoom and shape count as counters, marks and
  anomalies as instants.
- **Size** — S, a hand-written JSON writer over the same records. It only
  covers what the ring still holds.
- **Cost** — Only when asked for.
- **Risk** — Low. Opening a file in the web interface is the user's
  choice; draw sends nothing.
- **Extends** — D1.
- **Dependency** — None.
- **Budgets** — None at risk.

## Reproducing

### D4 Opt-in input record and replay

- **Value** — 4. The core is deterministic and has snapshots
  ([[Editor snapshots]]), so a snapshot plus the inputs after it would
  replay a core bug exactly. Backend and GPU bugs would not replay.
- **Problem** — Turning a report into a regression test by hand.
- **In use** — `draw --record DIR`, then a replay into a test.
- **Size** — L: a stable event format, time as an input, divergence check.
- **Cost** — Only in a recording session.
- **Risk** — High: it stores what was typed, against the privacy rule of
  ADR-T47-1, so it needs its own ADR.
- **Extends** — [[T74 Editor snapshots for tests]].
- **Dependency** — None.
- **Budgets** — Disk bound needed.

## Relation to the Vulkan task

[[T150 Optional Vulkan backend for the Gpu trait]] asks for a measurement
of driver overhead or frame pacing before any code (its AC-1). D1's split
of CPU work from submit and present, read through D2, is a way to take
that measurement on the target. It does not by itself time the GPU.
