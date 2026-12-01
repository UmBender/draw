---
id: ADR-T187-2
title: The windows crate on the Windows target only
status: accepted
kind: decision
date: 2026-12-01
task: T187
builds_on: [ADR-T127-3, ADR-T132-1, ADR-T142-1]
amends: [ADR-T127-3, ADR-T132-1]
supersedes: []
reverts: []
superseded_by:
reverted_by:
tags: [adr, windows]
---

# ADR-T187-2 The windows crate on the Windows target only

## Context

[[ADR-T127-3 The dependency list]] allows only `fontdue`, `png` and
`ttf-parser`; [[ADR-T132-1 Workspace of five crates with unsafe levels]]
allows `unsafe` only in `draw-sys` and `draw-gfx/src/gpu/gl.rs`. The Windows
port calls Win32, COM (Direct3D 11, DXGI) and the shell. Hand-written
declarations of COM vtables and reference counts would be the most
bug-prone `unsafe` of the port ([[Windows port proposal]] §3.2).

## Decision

1. Microsoft's **`windows` crate** is a dependency of `draw-sys` and
   `draw-gfx`, in `[target.'cfg(windows)'.dependencies]` only, pinned with
   `=` to one version (`=0.101.0` today), with only the features used.
   A Linux build never compiles it; it appears in `Cargo.lock` only.
2. Updates of the crate are deliberate commits, like every dependency.
3. `unsafe` is allowed in `draw-sys/src/win32/` (already inside
   `draw-sys/src/`) and, from [[T189 Direct3D 11 Gpu]], in
   `draw-gfx/src/gpu/d3d11.rs`. Each primitive keeps the rules of
   [[ADR-T142-1 dlopen through libc symbols and TEST markers]]: a safe
   wrapper, a `# Safety` section, a `// TEST:` marker naming its test.
4. `tests/deps.rs` knows the target of each dependency table: `windows` is
   allowed only under `cfg(windows)` of those two crates, and only pinned.

## Alternatives considered

- **`windows-sys`** (raw functions only) — leaves COM vtables and
  `Release` calls to hand-written `unsafe`.
- **Hand-written declarations**, as `dlopen` is on Linux — same problem,
  and a wrong signature is undefined behaviour no test is sure to find.

## Consequences

- Signatures come from Microsoft's metadata; COM objects release on `Drop`;
  `HRESULT` becomes `Result`.
- A clean Windows release build takes longer (estimate: 20–40 s).
- The crate releases often: it stays pinned and is updated on purpose.

## Rollback plan

Remove the target tables from the two manifests and the `win32` module;
`tests/deps.rs` then refuses the crate again. A rollback ADR records why.
