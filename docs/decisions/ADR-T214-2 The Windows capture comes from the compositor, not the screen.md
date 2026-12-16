---
id: ADR-T214-2
title: The Windows capture comes from the compositor, not the screen
status: accepted
kind: decision
date: 2026-12-16
task: T214
builds_on: [ADR-T214-1]
amends: [ADR-T214-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows, e2e]
---

# ADR-T214-2 The Windows capture comes from the compositor, not the screen

## Context

[[ADR-T214-1 Windows end-to-end runs capture the window and set the user folders aside]]
reads the client area from the screen. In the first CI run every capture was
the same picture: a black desktop with the corner of another, white window.
`draw.exe` was not in it, although it had the right size and drew its frames.

## Decision

`scripts/e2e.ps1 -Capture` calls `PrintWindow` with `PW_CLIENTONLY` and
`PW_RENDERFULLCONTENT` instead of copying the screen with `BitBlt`. The
rest of ADR-T214-1 stays.

## Alternatives

- **Find out what covers the window and move it:** depends on the CI image.
- **`--e2e-frame`:** has no toolbar or menus (ADR-T214-1).

## Consequences

- Other windows no longer change the result, in CI or on a user's desktop.
- A fault between the compositor and the screen is not seen.
- It needs Windows 8.1 or later.
