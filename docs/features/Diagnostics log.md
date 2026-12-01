---
title: Diagnostics log
task: "[[T47 Always-on diagnostics log]]"
adrs: ["[[ADR-T47-1 Flight recorder and capped session log]]", "[[ADR-T27-3 Crash report from a panic hook and split debug symbols]]", "[[ADR-T200-1 Frame context, marks and segments]]", "[[ADR-T201-1 Compact report beside each dump]]"]
tutorial: "[[47 A flight recorder for rare bugs]]"
shortcuts: ["Ctrl+Shift+L", "Ctrl+Shift+M"]
tags: [feature]
---

# Diagnostics log

## What it does

draw always keeps a short record of what it has been doing: the last
4 096 input, backend and frame events in memory, and a small log file on
disk. When something goes wrong (a panic, a doubled key, a burst of key
repeats), the last moments before it are written to a dump file next to
the log. You can attach that file to a bug report instead of trying to
make the bug happen again. Nothing is sent anywhere, and the record
never contains what you typed.

It also sums the whole session into *segments*: stretches at one zoom
band, tool, page and document size, or between two marks you drop. Each
keeps frame counts and frame time percentiles, so "it got slow when I
zoomed out" shows up in the numbers, even after the in-memory record has
forgotten it ([[T200 Segments, marks and frame context]]).

## How to use

| Action | Shortcut / setting |
|--------|--------------------|
| Write a dump of the last moments right now (e.g. just after seeing a bug) | `Ctrl+Shift+L` (the path is printed on stderr and in `draw.log`) |
| Drop a numbered mark ("it starts being slow here"), in any mode | `Ctrl+Shift+M` (shows `mark N` at the top for a moment and writes a `mark N:` line with zoom, shapes, tool and page) |
| Say more or less in `draw.log` | `--log off\|error\|warn\|info\|debug\|trace` (default `info`) |

**Where the files are:** `$XDG_STATE_HOME/draw/`, usually
`~/.local/state/draw/`:

| File | What it holds | Size |
|------|---------------|------|
| `draw.log` (and `draw.log.1`) | One line per session event: start-up (version, build id, backend, desktop, tablet), seat and device changes, key repeat settings, input after a long idle, slow frames, anomalies, marks, dumps, exit. Tablet tool added/removed: the first of each, then one count before the exit line | at most 512 KiB each |
| `dump-<UTC time>-<reason>.log` | The flight recorder: one line per recent event, oldest first, then the anomaly counts, then the `segments:` section of the whole session | about 450 KiB at most; the 5 newest are kept |
| `report-<UTC time>-<reason>.txt` | The compact report of the same moment (below) | 16 KiB at most; goes with its dump |
| `crash.log` | The panic report of [[ADR-T27-3 Crash report from a panic hook and split debug symbols]] | one report per panic |

**What to attach to a bug report:** the newest `report-*.txt` first; it is
small and enough for a slow-drawing bug. Add `draw.log`, and the newest
`dump-*.log` only for an input bug (a doubled or missing key, the pen):
press `Ctrl+Shift+L` right after you notice the bug if no dump was
written by itself. Add `crash.log` if draw crashed.

**The report.** Beside each dump, draw writes
`report-<UTC time>-<reason>.txt` ([[ADR-T201-1 Compact report beside each dump]]):
a few dozen lines that sum the whole session. It is removed with its
dump. It is plain text and reads like this:

```text
draw report v1
version 2.0.2
build 1a2b3c
backend wayland
tablet pen
uptime 125 s
segments 2 omitted 0
seg 1 start 0.000 length 41.020 reason start zoom mid 100-100% size 100-999 tool Pen page 1 shapes 0-120 merged 1
  kind append frames 1830 over16 0 cpu 1.152 2.048 9.400 present 8.192 16.384 17.001
worst 1
frame at 30.100 s full cpu 41.000 present 0.700 shapes 120 zoom 25%
```

Times are milliseconds (`cpu` and `present` are `p50 p95 max`); the five
`frame` lines are the slowest in the recorder, with the shapes and zoom
they were drawn at. `draw --report A.txt` prints a report and
`draw --report A.txt B.txt` also prints, for each pair of segments with
the same zoom band, size band and tool (the n-th with the n-th), the
change of CPU p50, p95 and maximum from A to B, and lists the segments
with no partner. Neither opens a window.

**The timeline.** `draw --trace-export dump-….log out.json` turns a dump
into a Chrome JSON trace; open it at <https://ui.perfetto.dev>. Each frame
is a slice as long as its CPU time (it ends when the frame was recorded;
the present time is in its arguments), zoom and shape count are counter
tracks, and marks, anomalies and segment starts are instants. The export
is read back from the dump text, so it holds nothing the dump does not
(no typed text), and the command opens no window and sends nothing
anywhere.

Levels: `info` is enough for most reports. `debug` adds keyboard focus
changes and frames over the 16 ms budget. `trace` copies every record
into `draw.log` too, which fills the 512 KiB quickly. `off` writes no log
and no automatic dumps, but `Ctrl+Shift+L` still works.

**Reading frames and segments.** A frame line reads
`frame full 1.234+0.500 ms 9 shapes zoom 100%`: CPU time (rendering,
overlay and command submission), then *present* time (the swap plus the
platform's wait for the next frame, an upper bound), the shape count and
the zoom. The dump ends with one `seg` line per segment and one `kind`
line per redraw kind it saw:

```text
segments: 3 kept (oldest first), none merged
seg 1 start 0.000 s length 41.020 s reason start zoom mid 100-100% shapes 0-120 size 100-999 tool Pen page 1
  kind append frames 1830 cpu p50 1.152 p95 2.048 max 9.400 ms over16 0 present p50 8.192 p95 16.384 max 17.001 ms
seg 2 start 41.020 s length 22.300 s reason zoom zoom far 25-30% shapes 120-120 size 100-999 tool Pen page 1
```

A segment starts at a mark (`reason mark 3`) or when the zoom band
(`far` under 50 %, `mid` to 200 %, `near` above), the tool, the page or
the size band (`<100`, `100-999`, `1k-9k`, `10k+`) changes and stays
changed for 2 s; shorter passes stay in the segment and only widen its
ranges. p50 and p95 are accurate to one histogram bucket (a quarter
octave, at most 25 %). After 64 segments the oldest are merged into one
`seg earlier … merged N` row.

## How it works

`src/shell/diag/` ([[ADR-T47-1 Flight recorder and capped session log]]):

- `ring.rs`: a fixed-capacity ring, allocated once. `event.rs`: the
  32-byte `Copy` records and the privacy rule. A plain text key is
  `text` and a character is only its class (`letter`, `digit`, …).
  Named keys and `Ctrl`/`Alt` shortcuts keep their names.
- `detect.rs`: the anomaly detectors, which are *held key pressed
  again*, *several chars for one key press*, *key repeat burst*,
  *keyboard re-created* and *backend queue overflow*, plus the idle
  watch and the line limiter (10 lines per topic and session).
- `file.rs`: UTC timestamps, the rotating `SessionLog`, and dump names
  and pruning.
- `segment.rs` ([[ADR-T200-1 Frame context, marks and segments]]): the
  zoom and size bands, the frame context, fixed-bucket histograms and
  the bounded segment list. Recording a frame allocates nothing.
- `report.rs` ([[ADR-T201-1 Compact report beside each dump]]): builds,
  renders, parses and compares reports. `file.rs` names the report of a
  dump and prunes it with the dump.
- `trace.rs` (T202): parses a dump's text and writes the Chrome JSON
  trace by hand (`--trace-export`).
- `mod.rs`: `Diag` and the global recorder. The app loop pushes one
  frame's input, tool and revision records under one lock
  (`shell::app::FrameRecorder`) before the swap, and the frame record
  with its context after it (`diag::frame`). `Ctrl+Shift+M` is caught
  before the editor like the dump chord (`app::MARK_CHORD`). The panic
  hook (`shell::crash`) uses `try_lock`.
- `vendor/miniquad/src/diag.rs`: the Wayland backend queues seat,
  keyboard, repeat timer, tablet and protocol error events. draw drains
  them every frame.

## Limits

- Fatal signals (`SIGSEGV`, `SIGABRT`) and `Ctrl-C` do not write a dump
  yet. `SIGUSR1` does not either. That is [[T48 Clean exit on Ctrl-C]].
- Backend events come only from the native Wayland backend. X11 records
  the app-level input and frames only.
- After a panic the dump is skipped if the recorder was locked at that
  moment. The crash report is still written.
- The idle line and the anomalies use frame time, so events within one
  frame share a timestamp. Backend events carry their own time.
- *Present* time cannot separate the swap from the wait for the next
  frame: both backends do the two in one call. On X11 it also holds the
  wait for the next event when nothing asked for another frame.
- Marks are numbered only; say what each meant when you report.
- A report keeps p50, p95 and maximum per segment and kind, not the
  histograms, and its worst frames come from the in-memory record, so
  they cover only its last seconds. Past 16 KiB the quietest segments are
  left out and the report says how many.
