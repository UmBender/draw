---
title: Windows
task: "[[T188 Win32 window thread and message loop]]"
adrs: [ADR-T187-1, ADR-T187-2, ADR-T187-3, ADR-T187-4, ADR-T187-5, ADR-T187-6, ADR-T187-7, ADR-T188-1, ADR-T203-1, ADR-T213-1, ADR-T218-1]
tutorial: ""
shortcuts: []
tags: [feature, windows]
---

# Windows

## What it does

draw runs natively on Windows 10 1809 and later, x86_64, from the
[[Windows port proposal]]. The port is built one task at a time; this note
grows with each of them.

- [[T188 Win32 window thread and message loop]] — the window: 1280×800
  logical pixels scaled to the monitor's DPI (Per-Monitor V2), a dark title
  bar, resizes and DPI changes while the user drags it, close and end of
  session. No drawing and no input yet.
- [[T192 Windows platform in main and the e2e suite]] — `draw.exe` opens
  the Windows platform with the Direct3D 11 renderer, starts without a
  console window, embeds its application manifest and checks the Windows
  version and the GPU before the window opens (WARP when no hardware
  device works).
- [[T203 Windows clean exit and crash dump]] — `draw.exe` closes with exit
  code 0; logging off flushes the autosave first; a native fault (an access
  violation, a stack overflow…) prints a `fatal exception:` line and writes
  a minidump to `%LOCALAPPDATA%\draw\crash.dmp`.
- [[T213 Native fault exit code on Windows]] — after a native fault the
  minidump is really written and the exit code is the exception code
  (`0xC0000005` for an access violation).
- [[T204 Windows e2e suite and release gate]] — end-to-end suite on Windows
  and release gate requiring the Windows job to pass.
- [[T211 Release gate reads the right Windows job]] — the gate selects the job
  by its display name, `windows (stable)`, and a test keeps it in sync with
  `ci.yml`.
- [[T193 Windows installer, signing and packages]] — hardened `draw.exe`
  (`+crt-static`, Control Flow Guard, `/CETCOMPAT`), embedded icon and
  version resource, per-user WiX MSI with `.draw` file association,
  portable zip, Authenticode signing via SignPath Foundation, and winget
  / Scoop manifests.
- [[T218 Present the frames on Windows]] — the window shows what is drawn:
  each drawn frame is presented, the picture follows the window's size and
  the swap chain sets the pace.

## How to use

### Install

On Windows 10 (1809) and later, x86_64:

- **Installer (`.msi`)**: `draw-<version>-x86_64-pc-windows-msvc.msi`
  installs per user to `%LOCALAPPDATA%\Programs\draw` with no
  administrator prompt, adds a Start menu entry, and associates `.draw`
  files (`HKCU\Software\Classes\.draw` → `UmBender.draw.1`) so opening a
  `.draw` file launches `draw.exe`. Uninstall from **Settings → Apps** or
  `msiexec /x`.
- **Portable (`.zip`)**: `draw-<version>-x86_64-pc-windows-msvc.zip`
  contains the signed `draw.exe` with no installer.
- **Package managers**: winget manifests in `packaging/windows/winget/`
  (`UmBender.draw`) and Scoop manifest in
  `packaging/windows/scoop/draw.json`.

### Running

Start `draw.exe` from Explorer, the Start menu or a terminal: no console
window opens. The command-line modes print to the terminal they were
started from (`--help`, `--version`, `--from-md`, `--report`,
`--trace-export` and refused arguments); started from Explorer they have
nowhere to print.

- `--backend` picks a Linux backend; on Windows it prints a warning and is
  ignored.
- `--gpu warp` (hidden, for debugging) forces the WARP software renderer;
  `--gpu auto` (the default) tries the hardware device first.
- `--skip-preflight` skips the version and GPU check; the GPU choice then
  comes from `--gpu` alone.

| Action | Shortcut / gesture |
|--------|--------------------|
| Close the window | the title bar's close button, `Alt+F4` |

Logging off or shutting down with unsaved work is safe: the autosave is
flushed before the session ends, and the next start recovers it. After a
native crash, attach `%LOCALAPPDATA%\draw\crash.dmp` and the
`fatal exception:` line of the diagnostics log to the bug report; the dump
opens in Visual Studio or WinDbg.

## How it works

- `crates/draw-sys/src/win32/window.rs` — the **window thread**
  ([[ADR-T187-4 A window thread on Windows]]): it registers the class,
  creates the window, applies `DWMWA_USE_IMMERSIVE_DARK_MODE` and pumps
  messages. The window procedure turns `WM_SIZE`, `WM_DPICHANGED`
  (applying the suggested rectangle), `WM_CLOSE` and `WM_ENDSESSION` into
  messages for the app thread, sent over a channel, then sets an
  auto-reset event. It never waits on the app thread, except at most 5 s
  for the flush at the end of a session
  ([[ADR-T188-1 A bounded flush wait at session end]]).
- `crates/draw-sys/src/win32/platform.rs` — `Win32Platform`, the app
  thread's side: `poll` drains the channel into `RawEvent::Resize`,
  `close_requested` and `session_ending`; `next_idle` waits on the event
  with `WaitForMultipleObjects` (0 % CPU). `next_frame` waits on the swap
  chain's frame-latency handle when `pace_frames` gave it one, and at most
  16 ms otherwise. `Win32Waker` wakes it from other threads. Dropping it
  releases the flush wait, stops the thread and joins it.
- `src/shell/app.rs` — `Presenter` brings the frames to the window
  ([[ADR-T218-1 The frame loop presents through the Gpu trait]]). The swap
  chain belongs to `D3d11Gpu`, so the frame loop presents through the
  `Gpu` trait; on Linux the same calls do nothing and the platform swaps
  the buffers. Each turn of the loop:
  1. `Gpu::resize_window` gets the window's size in physical pixels, before
     anything is drawn. The zero size of a minimized window is not passed on.
  2. The frame is drawn, then `Gpu::present` shows it, once. A turn that
     drew nothing presents nothing.
  3. `Platform::pace_frames` gives the platform the latency handle after a
     present and takes it away after a turn without one. Nothing would
     signal the handle then, and `next_frame` would wait for a full second.

  After a device loss the loop rebuilds its GPU resources, hands over the
  handle of the new swap chain and draws again. Any other failure of a
  resize or a present is logged and the app goes on; one that repeats every
  frame is logged once. The first presented frame writes
  `first frame presented` to the diagnostics log: look for it when a window
  stays blank.
- `crates/draw-sys/src/win32/decode.rs` — the pure message decoders and DPI
  arithmetic, compiled and tested on every OS.
- `crates/draw-sys/src/win32/event.rs` — the auto-reset event.
- Per-Monitor V2 awareness and `EnableMouseInPointer` are set once per
  process, before any window exists, so test binaries get them too.
- `src/main.rs` — `#![cfg_attr(windows, windows_subsystem = "windows")]`
  makes `draw.exe` a GUI program. The first call is
  `Win32Platform::restrict_dll_search()`
  (`SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`); then, only
  when `options::needs_console` says the mode prints,
  `Win32Platform::attach_parent_console()`
  (`AttachConsole(ATTACH_PARENT_PROCESS)`, a `false` result is ignored).
  The `#[cfg(windows)] start` runs the preflight, opens `Win32Platform`,
  builds `D3d11Gpu::for_window` and calls
  `app::run(platform, gpu, options, Backend::Windows, tablet)`: one arm, no
  `dyn` ([[ADR-T131-1 No dyn outside an allow-list]]).
- `src/shell/preflight.rs` — `check_windows_version` (10 build 17763, that
  is 1809, or later) and `choose_gpu` (hardware, then WARP; the last error
  in `NoGpuDevice`) are pure and tested on every OS; `run_windows` feeds
  them `Win32Platform::os_version()` (`RtlGetVersion`, which reports the
  real build, not the manifest's view) and real `D3d11Gpu::new` probes.
- `packaging/windows/draw.manifest` — Per-Monitor V2, `supportedOS`
  Windows 10/11, the UTF-8 active code page and long paths. `build.rs`
  embeds it with `/MANIFEST:EMBED` and `/MANIFESTINPUT:` only when the
  *target* is `windows`/`msvc` (read from `CARGO_CFG_TARGET_*`), so the
  Linux clippy of the Windows target and Linux builds are unaffected.
- `AttachConsole` and `RtlGetVersion` are looked up with
  `GetModuleHandleW` + `GetProcAddress`, so `draw-sys` needs no new
  `windows` crate features.
- End of session: `WM_QUERYENDSESSION` + `WM_ENDSESSION` reach the app as
  `session_ending`, which counts as a close request: the app flushes the
  autosave, drops the platform (releasing the bounded flush wait of
  ADR-T188-1) and returns exit code 0.
- `crates/draw-sys/src/win32/crash.rs` — the **native fault filter**
  ([[ADR-T203-1 A native fault filter and a minidump on Windows]]).
  `install_filter` sets `SetUnhandledExceptionFilter` once; on a fault the
  filter calls back with a `FaultInfo` (code and address), writes a
  `MiniDumpNormal` dump with `MiniDumpWriteDump` and returns
  `EXCEPTION_EXECUTE_HANDLER`, so the exit code is the exception code and
  no Windows Error Reporting dialog appears. `dbghelp.dll` is loaded by
  its full System32 path, never from the search path. `install_filter`
  loads it and finds `MiniDumpWriteDump` before any fault, with the
  imported `GetProcAddress`: calling `GetProcAddress` through a pointer
  ended the process with `0xC0000409` and no dump
  ([[ADR-T213-1 The fault filter finds its dump function before the fault]]).
  A lock lets one dump be written at a time, because `MiniDumpWriteDump`
  suspends the other threads and two calls at once can hang;
  `write_minidump` waits for it, the filter does not. When the filter
  writes no dump, it says why in a `minidump failed:` line on stderr.
  `fault_process` (a test aid) makes another process fault through a
  remote thread.
- `src/shell/crash.rs` — `install_hook` keeps the panic hook
  ([[ADR-T27-3 Crash report from a panic hook and split debug symbols]])
  and, on Windows, also installs the filter with the dump path
  `crash_dump_path(state_dir)`; `exception_line` formats
  `fatal exception: <name> (0x<code>) at 0x<address>` for the
  diagnostics log. `main.rs` is unchanged.
- `process_window` and `send_simulated` (in `platform.rs`) find another
  process's window and send it the same simulated messages as
  `Win32Platform::simulate`; `tests/windows_process.rs` uses them to draw,
  close, end the session and fault a real `draw.exe`. Every test there
  kills `draw.exe` after its own limit (window 30 s, exit 20 s), and the
  `windows` CI job stops after 60 minutes.
- `.cargo/config.toml` — enables `+crt-static`, `control-flow-guard`, and
  `/CETCOMPAT` for `x86_64-pc-windows-msvc` only.
- `build.rs` + `packaging/windows/draw.rc` + `packaging/windows/draw.ico`
  — embeds the multi-size application icon (48, 128, 256 px) and
  `VS_VERSION_INFO` resource via `rc.exe` when targeting `windows`/`msvc`.
- `packaging/windows/draw.wxs` — WiX v4+ per-user MSI (`Scope="perUser"`,
  `LocalAppDataFolder`, `ProgramMenuFolder`, `HKCU` `.draw` association).
- `packaging/windows/winget/` and `packaging/windows/scoop/draw.json` —
  package manager manifests matching the crate version and release URLs.
- `.github/workflows/release-windows.yml` — builds the hardened
  `draw.exe`, uploads `draw.pdb` as a CI artifact, builds the MSI with
  `wix build`, signs `draw.exe` and the `.msi` via SignPath Foundation
  (using `SIGNPATH_API_TOKEN`, `SIGNPATH_ORGANIZATION_ID`,
  `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_SIGNING_POLICY_SLUG` secrets),
  verifies signatures with `signtool verify /pa`, builds the portable zip,
  runs `cargo test --test packaging -- --ignored --test-threads=1`, and
  attaches the packages to the GitHub Release on `v*` tags.
  Signing and the signature check run only on `v*` tags, where a missing
  secret fails the run. A manual run (`gh workflow run release-windows.yml
  --ref <branch>`) is an unsigned rehearsal ([[T215 Unsigned rehearsal of the Windows packages]]):
  it skips only `release_artifacts_are_signed`, uploads the artifact as
  `draw-windows-x86_64-unsigned` and publishes nothing.

## Limits

- The end-to-end suite is [[T204 Windows e2e suite and release gate]].
- The end-to-end suite compares what the window shows on the CI machine
  ([[T214 Windows end-to-end suite runs green]]). Drawing, resizing,
  minimizing and restoring on a real machine is a manual check.
- The process tests run only in the Windows CI job; logging off with
  unsaved work and signing in again is a manual check.
- Starting from Explorer and from a terminal without a console window is a
  manual check on the CI build.
- The tests drive a modal loop and a DPI change with
  `Win32Platform::simulate`; a real drag across monitors with different
  scales is a manual check.
- Release signing requires the owner to configure the SignPath Foundation
  project and repository secrets (`SIGNPATH_API_TOKEN`,
  `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`,
  `SIGNPATH_SIGNING_POLICY_SLUG`); MSI install/uninstall and `.draw`
  double-click are manual checks on Windows.
