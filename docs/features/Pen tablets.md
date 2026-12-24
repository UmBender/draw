---
title: Pen tablets
task: "[[T34 Pen tablet input]]"
adrs: ["[[ADR-T34-1 Tap slop for pen tablets detected at start-up]]", "[[ADR-T35-1 Vendored miniquad with a pen tablet patch]]", "[[ADR-T35-2 Pressure as per-point width factors on pen strokes]]", "[[ADR-T40-1 Tablet stream wins over copied wl_pointer input]]", "[[ADR-T42-1 Pen tip bounces join the stroke]]"]
tutorial: "[[34 Telling a tap from a drag]]"
shortcuts: []
tags: [feature]
---

# Pen tablets

## What it does

A pen tablet draws like a mouse: the tip drives the current tool, hovering
moves the cursor, and the barrel buttons act as the middle (pan) and right
(erase) buttons when the compositor passes them on. Holding one and
touching down pans or erases even when the tablet reports the tip just
before the button, as the HUION 420 does: a middle or right press that
comes before the tip has moved takes over the tip's press. With the Pen tool,
**pressure** sets the width along the stroke: a normal (half) press draws
the chosen width, a light touch down to ¼ of it, a hard press up to 2×
(T35). This works on both backends, and the pen also draws on the native
Wayland backend. When a tablet is
attached draw switches to **pen mode**: a tap that stays within 16 px of
where the tip landed counts as a clean click, so a tap selects with Select
instead of dragging the shape, and makes no tiny shape with Rect. A line
drawn in one movement stays **one stroke** even when the tip bounces off
the tablet for a split second (T42).

On Android the pen draws on the screen itself and does not slip, so there the
tap radius is 4 dp ([[ADR-T276-1 A pen on the screen gets a small tap slop]]).

## How to use

| Action | How |
|--------|-----|
| Pen mode | automatic when `/proc/bus/input/devices` lists a pen; the toolbar shows **pen** at the bottom |
| Turn it off (e.g. mouse users with a tablet plugged in) | `draw --tablet off` |
| Force it on | `draw --tablet on` |
| Pan / erase with the pen | barrel buttons, if they reach the app as middle / right (both do on native Wayland) |
| Thin / thick pen strokes | press lighter / harder; `[` / `]` still set the base width |

At start-up pen mode prints one line, e.g.
`draw: pen tablet "HUION 420 Pen" found: taps within 16 px are clicks;
--tablet off turns this off`. An unknown `--tablet` value is refused with
exit code 2.

**Map the tablet to one monitor.** Spread over two monitors, a 16:9 tablet
stretches strokes 2:1 and a 1 mm slip of the tip becomes 36 px. On
Hyprland: `output = current` in the `input:tablet` section; on X11:
`xinput map-to-output "<pen device>" <output>`.

## How it works

Tap slop: [[T34 Pen tablet input]]. Pressure and native Wayland:
[[T35 Pen pressure and native Wayland tablets]], tutorial
[[35 Reading a pen through a patched window library]].


- `core::tap::TapFilter` sits at the top of `Editor::handle`. After a press
  it holds back moves within the slop, delivers a release inside the slop
  at the press point, and lets the drag through once the pointer leaves the
  slop: the last held move first, then the move that left. Keys, wheel,
  characters and non-finite events pass unchanged. A slop of 0 (the
  default) is a no-op.
- `shell::tablet::choose` decides from the `--tablet` mode and the device list. A
  pen is a device with the `BTN_TOOL_PEN` key and the `ABS_X` / `ABS_Y`
  axes. The file is world-readable and visible inside the Flatpak sandbox.
- `shell::app::run` builds the editor with `with_tap_slop(16)` in pen mode;
  `shell::toolbar::pen_badge` is where the badge is drawn.

- **Pressure** (T35, T176, T196) on X11 reads the pen's `Abs Pressure`
  valuator from `XI_RawMotion` events after negotiating XInput 2.1 (so
  raw motion keeps arriving during the implicit pointer grab of a button
  press) and logs each valuator device's pressure axis and range under
  `--log debug`; on Wayland it binds `zwp_tablet_v2` and turns tool
  frames into pointer events. Before each pen pointer event the backend
  emits `RawEvent::Tablet`; `shell::input_map::Collector` pairs samples
  with events by position and emits `InputEvent::Pressure`.
- Hyprland also copies the pen onto `wl_pointer`; the copy before each
  tip-down stole the press's sample, so native Wayland strokes had no
  pressure until T40. While a tool is in proximity the Wayland backend
  drops `wl_pointer` motion and buttons (`miniquad::pen::pointer_shadowed_by_pen`,
  [[ADR-T40-1 Tablet stream wins over copied wl_pointer input]]).
- The editor hands the pressure to every tool in `Pointer::pressure`; only
  the Pen tool uses it, storing `core::pressure::width_factor` per point in
  `Shape::Stroke::widths`
  ([[ADR-T35-2 Pressure as per-point width factors on pen strokes]]). The
  smoother carries the factors through resampling, EMA and RDP;
  `Batch::polyline_widths` draws them.

- **Tip bounces** (T42). Some tablets report the tip lifting for 10–60 ms
  mid-line. In pen mode `Collector` holds a pen's left release back for
  `PEN_BOUNCE_WINDOW` (60 ms); a pen left press inside the window drops
  both and emits a move to the press point, so the stroke goes on. The
  app calls `flush_bounce` every frame and `schedule_update` while a
  release is held; any key, wheel or other button flushes it first
  ([[ADR-T42-1 Pen tip bounces join the stroke]]).

## Limits

- **No tilt, rotation or eraser end.** Pressure only changes pen strokes;
  shapes, the eraser and selection ignore it.
- On X11 a pressure change with the pen held still shows up with the next
  movement.
- On the owner's HUION 420 under Hyprland only one barrel button reaches
  Xwayland apps (as middle), although the kernel reports both. The native
  Wayland backend gets both.
- On native Wayland the mouse is ignored while the pen is in proximity
  of the window.
- The takeover cannot undo a Bucket fill of a rectangle or ellipse,
  which happens on the tip's press. Grid cells commit on release, so a
  takeover before the first move cancels them.
- In pen mode a pen stroke ends up to 60 ms after the tip lifts, and two
  pen strokes less than 60 ms apart join with a straight segment.
- miniquad cannot tell a pen from a mouse, so with a tablet attached the
  mouse gets the 16 px slop too: drags shorter than that become clicks.
