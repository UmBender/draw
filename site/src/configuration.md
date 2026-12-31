# Configuration

There is no config file: shortcuts are fixed on purpose, and colours are
set at build time (see [Theme](#theme)).
The command line takes a file (`draw file.draw`) and the flags below;
nothing else. An existing drawing opens and `Ctrl+S` writes over it. An empty
or missing file opens a blank canvas, and the first `Ctrl+S` writes it, like
`vim file.draw`; nothing is created before that. A damaged, newer or binary
file is never overwritten. A flag takes its value as `--flag value` or
`--flag=value`; `-d` is the only short flag.
An unknown flag or a bad value is refused with exit code 2. draw has no
settings in environment variables.

## Command-line options

| Flag | Values | Effect |
|------|--------|--------|
| `-d`, `--detach` | none | Start the window in a detached background process and return to the shell (Linux, Windows). A file that cannot be used, or one whose folder does not exist, is reported in the terminal (exit code 1) and no window starts |
| `--background` | `<file.png>` | Load a PNG image as the locked background layer of the active page (cannot be combined with a positional `.png` file; passing `draw image.png` directly opens a new unsaved drawing with that image as its background) |
| `--session` | `<id>` | Start a study session, or go on with it, in its own drawing and with the tablet interface. Needs `--session-document`; cannot be combined with a drawing or `--background` |
| `--session-document` | `<file>` | Where the session writes its drawing |
| `--question` | `<ref>` | Turn to the page of this question, which gets one the first time. Needs `--session` and `--session-picture` |
| `--session-picture` | `<file>` | Where the session writes the PNG of that page |
| `--from-md` | `<file> [out.draw]` | Convert a Markdown file to `.draw` and exit |
| `--recover` | `[prev]` | Open the last autosave (or the one before it) |
| `--report` | `<a> [b]` | Print a diagnostics report, or compare two, and exit |
| `--trace-export` | `<dump> <out.json>` | Write a dump as a Perfetto trace (Chrome JSON) and exit |
| `--help` | none | Show command-line help and exit |
| `--version` | none | Show the version and exit |

### Debugging

Flags for troubleshooting only (`draw --help` lists them too):

| Flag | Values | Effect |
|------|--------|--------|
| `--log` | `off`, `error`, `warn`, `info` (default), `debug`, `trace` | Diagnostics log level |
| `--frame-times` | none | Log how long each re-render takes |
| `--skip-preflight` | none | Skip the startup check for a display and libraries (for instance on NixOS) |
| `--backend` | `wayland` (default on Wayland sessions), `x11` | Window backend on Linux; `x11` stays supported (see [Window backend](#window-backend)) |
| `--renderer` | `layers` (default), `retained` (experimental) | Document drawing backend |
| `--msaa` | `off`/`1`, `2`, `4` (default), `8` | Anti-aliasing samples; lower it on a very weak GPU |
| `--tablet` | `auto` (default), `on`, `off` | Pen mode: hold pen taps still (see [Pen tablets](#pen-tablets)) |

```sh
draw --msaa off
cargo run --release -- --frame-times
```

### Theme

Every colour is a constant in [`src/theme.rs`](https://github.com/UmBender/draw/blob/main/src/theme.rs), grouped by
where it shows (canvas, drawing colours `1`–`6`, selection and marquee,
snapping, formulas, toolbar). There is no option, variable or file for
colours: edit the file and rebuild.

1. Change a value — `#RRGGBB` from any palette is written `0xRRGGBB`; an
   `_ALPHA` is an opacity from `0` (invisible) to `255` (opaque).
2. `cargo test theme` — checks the six drawing colours are distinct and
   that `INK` and `SELECTION_OUTLINE` stand out from `CANVAS` (3:1
   contrast). Update `theme_matches_kanagawa_dragon`, which pins the
   shipped values.
3. `cargo build --release` (or `scripts/package.sh` for the packages).

Example, a lighter background with darker ink — a light background needs
a dark ink:

```rust
pub const CANVAS: u32 = 0xf2ecbc;
pub const TEXT_ON_FILL: u32 = 0xf2ecbc;
pub const INK: u32 = 0x1f1f28;
```

### Window backend

On a Wayland session draw is a native Wayland app; X11 can be selected
explicitly with `--backend x11`.

**X11 is supported**, both XWayland on Wayland sessions and plain X11
sessions, and is not scheduled for removal. Native Wayland stays the
default on Wayland sessions; X11 can be forced (for instance if text looks
blurrier under fractional scaling), see [Debugging](#debugging).

### Pen tablets

A pen tablet (Wacom, Huion, XP-Pen, …) works like a mouse: the tip draws
with the current tool, hovering moves the cursor, and the barrel buttons do
what the middle (pan) and right (erase) mouse buttons do, if the compositor
passes them on.

A pen tip slips a little while it touches down and lifts, so a tap would
reach the tools as a tiny drag. When a tablet is attached, draw finds it in
`/proc/bus/input/devices`, prints one line naming it, and shows **pen** at
the bottom of the toolbar. In this pen mode a tap that stays within 16 px of
where it landed is a clean click: it selects with Select, places the caret
with Text, and draws nothing with Rect or Ellipse. Strokes start once the
pen has moved 16 px and then catch up. A mouse on the same machine gets the
same 16 px, so if the guess is wrong you can force pen mode on or off (see
[Debugging](#debugging)).

Map the tablet to **one monitor** in your compositor, otherwise strokes are
stretched and taps slip further. On Hyprland put `output = current` (or a
monitor name) in the `input:tablet` section; on X11 use
`xinput map-to-output <pen device> <output>`.

**Pressure.** With the Pen tool, pressing harder draws a thicker line: a
normal (half) press gives the width chosen with `[` / `]`, a light touch
down to a quarter of it, a hard press up to twice. Mouse strokes and the
other tools are unchanged. Pressure works on native Wayland, where the pen
also draws and both barrel buttons pan and erase and the mouse is ignored
while the pen hovers over the window, and on the X11 backend.
Tilt, rotation and the eraser end of the pen are not used.
