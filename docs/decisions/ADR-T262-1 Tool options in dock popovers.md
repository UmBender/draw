---
id: ADR-T262-1
title: Tool options in dock popovers
status: accepted
date: 2026-12-25
task: T262
builds_on: [ADR-T231-1, ADR-T260-1]
amends: []
supersedes: []
reverts: []
tags: [adr, android, ui]
---

# ADR-T262-1 Tool options in dock popovers

## Context

The Style panel mixes colours with width, smoothing, helpers and grid size,
whatever the tool. T262 opens the options of a tool on a second tap on it.

## Decision

1. The options are dock popovers, one per tool with options:
   `ActivePopover::Pen`, `Eraser` and the existing `Shapes`. They use the
   anchor, the clamping, Back and the tap outside of the other popovers.
   `src/shell/tool_options.rs` lays them out.
2. *Keep proportions* is a flag of the shell. While it is on and the tool is
   Rectangle or Ellipse, the shell sets `shift` on the pointer events it gives
   to the editor. The core, its commands and the snapshot format do not change.
3. The Style panel keeps only the colours. Smart Snap goes to the settings as
   *Snap to other shapes*, a sixth key (`snap`) of the settings file. A file
   without the key gives the default, `off`.

## Consequences

- With the switch on, `Shift` changes nothing more; with it off, `Shift` works
  as before.
- A recorded trace holds the pointer events with `shift`, so it replays without
  knowing the switch.
- The Compact dock has no Shapes button: there, numbering and the size of the
  grid are in the command list.

## Alternatives

- A `Command` and a helper in the core for *Keep proportions*: it would change
  the snapshot format for something that only the tablet interface shows.
- One `ToolOptions` popover that follows the tool in use: its place and content
  would jump when the tool changes by another way.
