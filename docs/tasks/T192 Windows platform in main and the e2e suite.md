---
id: T192
title: Windows platform in main and the e2e suite
status: done
wave: 81
branch: task/T192-windows-platform-in-main-and-the-e2e-suite
depends_on: [T189, T191]
adrs: []
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T192 Windows platform in main and the e2e suite

## Goal

`main` runs `app::run::<Win32Platform, D3d11Gpu>` on Windows and the
process is a Windows program at startup: no console window (except for
the command-line modes), the manifest embedded, and a preflight that
checks the Windows version and falls back to WARP. Clean exit, crash dump
and the end-to-end suite are [[T203 Windows clean exit and crash dump]] and
[[T204 Windows e2e suite and release gate]].

## Known facts (2026-11-24)

- Decisions: [[Windows port proposal]] §3.3, §3.6 and §4.
- `main` keeps the `match` over backends with no `dyn`
  ([[ADR-T131-1 No dyn outside an allow-list]]); on Windows there is one
  arm.
- `#![cfg_attr(windows, windows_subsystem = "windows")]` hides the
  console; `--help`, `--version` and `--from-md` attach to the parent
  console with `AttachConsole(ATTACH_PARENT_PROCESS)`.
- The first call is `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`.
- The application manifest (Per-Monitor V2, `supportedOS`, UTF-8 code
  page, long paths) is embedded through MSVC linker arguments from a new
  `build.rs`, which does nothing when the target is not Windows, so the
  Linux clippy of T187 still runs.
- Preflight on Windows checks the version (10 1809 or later) and that a
  D3D11 device or WARP can be created. A hidden debugging flag
  `--gpu warp` forces WARP (no environment variables:
  `tests/no_draw_env.rs`).
- Windows tests run only on the Windows CI job (proposal, question 7).
- The task was split on 2026-12-02 (it had 8 ACs and 17 owned-file lines,
  too big for the batch): the crash filter and clean exit went to T203, the
  e2e suite and the release gate to T204. The file name keeps the old
  title so the links in other notes stay valid; rename it at integration.

## Spec

Final (spec step, 2026-12-03). "(Windows)" tests are `#[cfg(windows)]`
and run only on the Windows CI job; every other test runs on Linux too.

- **AC-1** — `main` runs the Windows arm; `--backend` on Windows warns
  and is ignored.
  - `src/main.rs` gains `#[cfg(windows)] fn start(options)` that calls
    `block_on(app::run(platform, gpu, options, Backend::Windows, tablet))`
    with a `Win32Platform` and a `D3d11Gpu::for_window(platform.handle(),
    platform.client_size(), D3d11Options { warp, debug: false })`; the
    `#[cfg(not(any(target_os = "linux", windows)))]` stub keeps the old
    "not ready" message. No `dyn` (ADR-T131-1).
  - `Backend` gains `Windows` (`name()` = `"windows"`;
    `from_name("windows")` stays `None`: the flag only picks Linux
    backends).
  - `pub fn backend::ignored_on_windows(requested: Option<Backend>) ->
    Option<String>`: `Some(warning)` naming `--backend` when a backend was
    asked for, `None` otherwise. `start` prints it to stderr and logs it.
  - Tests: `main_runs_the_windows_arm` (source test in `src/main.rs`:
    the `cfg(windows)` `start` names `Win32Platform`, `D3d11Gpu`,
    `Backend::Windows`, `app::run` and no `dyn`),
    `backend_flag_is_ignored_on_windows`,
    `no_backend_flag_gives_no_windows_warning`,
    `windows_backend_is_not_a_flag_value` (all three in `backend.rs`).
- **AC-2** — Console: only the command-line modes attach to the parent
  console; the window mode never does.
  - `#![cfg_attr(windows, windows_subsystem = "windows")]` in `main.rs`.
  - `pub fn options::needs_console(parsed: &Parsed) -> bool`: `true` for
    `Help`, `Version`, `Refused(_)` and `Run` with `from_md`, `report` or
    `trace_export` set; `false` for a plain `Run` (window).
  - `Win32Platform::attach_parent_console() -> bool` (associated fn,
    `AttachConsole(ATTACH_PARENT_PROCESS)`), called by `main` only when
    `needs_console` is true; a `false` result is ignored (no console, e.g.
    started from Explorer).
  - Tests: `console_attach_only_for_cli_modes`,
    `console_attach_for_refused_arguments`,
    `console_not_attached_for_the_window` (pure, `tests/options.rs`);
    `draw_exe_prints_the_version_in_a_console` (Windows,
    `tests/windows_main.rs`: `draw.exe --version` prints
    `draw <CARGO_PKG_VERSION>` and exits 0).
- **AC-3** — The manifest is embedded: Per-Monitor V2, `supportedOS`
  (Windows 10/11), the UTF-8 active code page and long paths.
  - `packaging/windows/draw.manifest` (new) holds the XML; `build.rs`
    (new) prints `cargo:rerun-if-changed` and, only when
    `CARGO_CFG_TARGET_OS == "windows"` and `CARGO_CFG_TARGET_ENV ==
    "msvc"`, `cargo:rustc-link-arg-bins=/MANIFEST:EMBED` and
    `/MANIFESTINPUT:<abs path>`; any other target: nothing.
  - Tests: `manifest_declares_per_monitor_v2_utf8_and_long_paths`
    (reads the file: `PerMonitorV2`, `<activeCodePage>UTF-8`,
    `<longPathAware>true`, the Windows 10 `supportedOS` id),
    `build_script_links_the_manifest_only_for_windows_msvc` (source test
    of `build.rs`), both in `tests/windows_main.rs` and run on Linux;
    `draw_exe_has_the_manifest` (Windows: the bytes of
    `CARGO_BIN_EXE_draw` contain `PerMonitorV2` and `UTF-8`).
- **AC-4** — Preflight refuses Windows older than 10 1809 and falls back
  to WARP when no hardware device works; `--gpu warp` forces WARP.
  - In `src/shell/preflight.rs` (pure, every OS):
    `pub struct WindowsVersion { pub major: u32, pub minor: u32, pub
    build: u32 }`, `pub const MIN_WINDOWS_BUILD: u32 = 17763`,
    `pub enum GpuChoice { Hardware, Warp }`,
    `Problem` gains `WindowsTooOld(WindowsVersion)` and
    `NoGpuDevice(String)` (with `Display` text),
    `pub fn check_windows_version(version: WindowsVersion) -> Result<(),
    Problem>` (major > 10, or 10 with build ≥ 17763),
    `pub fn choose_gpu(force_warp: bool, try_device: impl FnMut(GpuChoice)
    -> Result<(), String>) -> Result<GpuChoice, Problem>` (hardware first
    unless forced, then WARP; the last error in `NoGpuDevice`).
  - `#[cfg(windows)] pub fn preflight::run_windows(skip: bool, gpu:
    GpuMode) -> Result<GpuChoice, Problem>` uses
    `Win32Platform::os_version() -> (u32, u32, u32)` and probes with
    `D3d11Gpu::new(D3d11Options { warp, debug: false })`; `skip` returns
    the choice from the flag without probing.
  - `options`: `pub enum GpuMode { Auto, Warp }` (default `Auto`),
    `Options.gpu: GpuMode`, flag `--gpu auto|warp` (any case), hidden:
    not in `--help`. Unknown value → `Refused`.
  - `Win32Platform::restrict_dll_search() -> bool`
    (`SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`) is the
    first call of the Windows `main`.
  - Tests: `windows_preflight_needs_1809`,
    `windows_preflight_accepts_1809_and_later`,
    `windows_preflight_falls_back_to_warp`,
    `windows_preflight_forced_warp_skips_hardware`,
    `windows_preflight_fails_when_no_device_works` (pure, `preflight.rs`);
    `gpu_defaults_to_auto`, `gpu_flag_takes_warp_in_any_case`,
    `gpu_flag_refuses_unknown_values` (`tests/options.rs`);
    `help_does_not_list_the_gpu_flag` (`src/main.rs`);
    `windows_preflight_passes_on_the_ci_runner` (Windows,
    `tests/windows_main.rs`: `os_version()` ≥ 10.0.17763 and
    `choose_gpu` over real `D3d11Gpu::new` succeeds).

Manual check (the owner's friend): the CI build of the branch starts
from Explorer and from a terminal without a console window.

## Out of scope

- Clean exit, log-off flush and the crash dump ([[T203 Windows clean exit and crash dump]]).
- The e2e suite and the release gate ([[T204 Windows e2e suite and release gate]]).
- Installer, signing, icon, hardening flags
  ([[T193 Windows installer, signing and packages]]).

## Files owned

- `src/main.rs`, `build.rs` (new), `packaging/windows/draw.manifest` (new)
- `src/shell/mod.rs` (the `preflight` module's cfg; owner, 2026-12-09)
- `src/shell/preflight.rs`, `src/shell/options.rs`, `src/shell/backend.rs`,
  `src/shell/gpu_native.rs`
- `crates/draw-sys/src/win32/console.rs` (new), `crates/draw-sys/src/win32/platform.rs`
- `tests/options.rs`, `tests/windows_main.rs` (new)
- `tests/ci.rs` (drop T187's "until T192" no-window test; owner, 2026-12-09)
- `docs/features/Windows.md` (extend the note from T188)
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T192): specify the Windows main, console and preflight`
- [x] tests — `test(T192): add failing tests for the Windows main`
- [x] models — `feat(T192): add the Windows arm, console and preflight types`
- [x] behaviour — `feat(T192): run draw.exe on Windows`
- [x] quality — `chore(T192): pass clippy and rustfmt`
- [x] docs — `docs(T192): extend the Windows feature note`

## Log

- 2026-11-24 — written from the Windows port proposal.
- 2026-12-02 — split (batch size gate): clean exit and the crash dump went
  to T203, the e2e suite and the release gate to T204.
- 2026-12-03 — spec step (batch): branch from
  `task/T191-windows-pen-and-clipboard` (T189 and T191 in `review`).
- 2026-12-03 — UNATTENDED CHOICE: no `crates/draw-sys/src/win32/console.rs`.
  Wiring a new module needs `crates/draw-sys/src/win32/mod.rs`, which is
  not owned; the console, DLL-search and version calls are associated
  functions of `Win32Platform` in `platform.rs` (already re-exported).
- 2026-12-03 — UNATTENDED CHOICE: `AttachConsole` and `RtlGetVersion`
  are looked up with `GetModuleHandleW` + `GetProcAddress`
  (`Win32_System_LibraryLoader`, already enabled) instead of adding the
  `Win32_System_Console` / `Win32_System_SystemInformation` features to
  `crates/draw-sys/Cargo.toml`, which is not owned. `RtlGetVersion` is
  used because `GetVersionExW` reports the manifest's view, not the real
  build. Owner may prefer the features: a later task can swap them in.
- 2026-12-03 — UNATTENDED CHOICE: `--report`, `--trace-export` and
  refused arguments also attach to the parent console (they print, like
  `--help`, `--version` and `--from-md`); only the window mode stays
  detached.
- 2026-12-03 — UNATTENDED CHOICE: a `Backend::Windows` variant instead of
  passing a Linux backend to `app::run` on Windows; `--backend windows` is
  not accepted (the flag only picks Linux backends).
- 2026-12-03 — tests step (batch): the tests of AC-1..AC-4 are written and
  red (missing items). Contract details the tests pin: `WindowsVersion`
  and `GpuChoice` derive `Debug, Clone, Copy, PartialEq, Eq`; an extra test
  `windows_preflight_prefers_hardware` (hardware tried once, chosen when it
  works); `main_runs_the_windows_arm` finds `#[cfg(windows)]\nfn start(`
  and also checks the `windows_subsystem` attribute and the calls
  `restrict_dll_search()`, `attach_parent_console()` and `needs_console(`
  in `main.rs`; `build.rs` reads the target from `CARGO_CFG_TARGET_*`,
  never `cfg!(windows)`. `Options` gains `gpu`, so the models step must
  update the struct literals that build `Options`.
- 2026-12-03 — models step (batch): types and `todo!()` signatures in
  `preflight.rs`, `options.rs`, `backend.rs`, `platform.rs` and a
  `#[cfg(windows)] start` stub in `main.rs`; the manifest is final;
  `build.rs` only has the `rerun-if-changed` lines (link arguments in the
  behaviour step). The Linux `match` maps `Backend::Windows` to X11
  (`choose` never returns it). Not compiled for Windows here (no Windows
  target installed): the Windows CI job checks `platform.rs` and the
  Windows `start`. Left for behaviour: the `todo!()` bodies, the
  `windows_subsystem` attribute, the console / DLL-search calls in
  `main`, the `--gpu` flag parsing, `build.rs` link args.
- 2026-12-03 — behaviour step (batch): the `todo!()` bodies, the
  `windows_subsystem` attribute, `restrict_dll_search` / console attach in
  `main`, `--gpu` parsing and the `build.rs` link arguments are in; the new
  `unsafe` blocks in `platform.rs` carry `// TEST:` markers (ADR-T142-1)
  naming the Windows tests of `tests/windows_main.rs`. Linux tests green;
  the Windows code is not compiled here (the Windows CI job checks it).
  Left for quality: `cargo fmt` (import order and one `match` line in
  `main.rs`), clippy.
- 2026-12-03 — BLOCKED (batch): the `clippy-windows` gate of
  `scripts/check.sh` (`cargo clippy --target x86_64-pc-windows-msvc
  --workspace --all-targets -- -D warnings`) fails with E0432/E0433
  "could not find `preflight` in `shell`" (`src/main.rs:188`, `:207`,
  `tests/windows_main.rs:84`): `src/shell/mod.rs:19` declares
  `pub mod preflight;` under `#[cfg(target_os = "linux")]`, so the Windows
  `start` and the Windows test cannot reach `run_windows` / `GpuChoice`.
  `src/shell/mod.rs` is not in *Files owned* and the plan forbids outside
  files. `preflight.rs` itself only uses std (the Windows part is under
  `#[cfg(windows)]`), and the lib compiles for Windows without it.
  Recommended fix: allow `src/shell/mod.rs` for T192 and change that cfg to
  `#[cfg(any(target_os = "linux", windows))]`. The `cargo fmt` output of
  the quality step is in stash `batch-T192-2026-12-03 cargo fmt (quality
  step, unfinished)`; re-running `cargo fmt --all` reproduces it.
- 2026-12-09 — owner: `src/shell/mod.rs` joins *Files owned* so `pub mod
  preflight;` can compile on Windows (`#[cfg(any(target_os = "linux",
  windows))]`); `main` merged into this branch (preflight.rs: kept both the
  Windows preflight and T206's Flatpak check). Resume at the quality step.
- 2026-12-09 — quality step (batch): `pub mod preflight;` now compiles on
  Windows; `cargo fmt --all` re-run (the old stash is stale, not applied);
  `tests/windows_main.rs` gets `#![allow(clippy::expect_used)]` like the
  other integration tests (no test changed). Windows clippy and
  `scripts/check.sh` green locally. Left: push, Windows CI run, docs step.
- 2026-12-09 — BLOCKED (batch): pushed `72842e4`; CI run 48411585321:
  msrv, gates and coverage green, but the `windows` job hangs in
  `./scripts/check.ps1` (over 50 min; the job has no `timeout-minutes`, so
  it runs until GitHub's 6 h limit; `gh run cancel` is not allowed in the
  batch). Cause: `tests/ci.rs:1299-1316`
  `windows_without_a_window_backend_exits_with_a_message` (T187 AC-7,
  documented "until T192") runs `draw.exe` with no arguments and waits for
  exit code 1; with T192 the Windows arm opens the window and never exits.
  `tests/ci.rs` is not in *Files owned*. Recommended fix: allow
  `tests/ci.rs` for T192 and delete that test (its contract ends with
  T192; `draw_exe_prints_the_version_in_a_console` covers starting
  `draw.exe`), cancel run 48411585321, and consider a `timeout-minutes` on
  the `check.ps1` step in `.github/workflows/ci.yml`. Then push again and
  wait for the Windows job before the docs step.
- 2026-12-09 — owner: `tests/ci.rs` joins *Files owned*;
  `windows_without_a_window_backend_exits_with_a_message` (T187 AC-7, valid
  "until T192") is deleted, since `draw.exe` now opens its window;
  `draw_exe_prints_the_version_in_a_console` still covers starting it. CI run
  48411585321 cancelled. Resume: push, wait for the Windows job, docs step.
- 2026-12-09 — pushed `25f3494`; CI run 48421506574 green on every job
  (gates, msrv, coverage, windows: the Windows tests of
  `tests/windows_main.rs` ran there). Docs step: [[Windows]] extended
  (what T192 adds, how to use, how it works, limits). No new ADR; no
  tutorial (`tutorial: ""`). Left for the owner: the manual check (start
  from Explorer and a terminal without a console window) and the file
  rename at integration.
- 2026-12-09 — merged into `main`. The manual check (start the CI build from Explorer and a terminal without a console window) is still the owner's to do; the file rename the *Known facts* ask for is left, since many notes link the current name.
