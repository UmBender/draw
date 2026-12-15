---
id: T193
title: Windows installer, signing and packages
status: review
wave: 84
branch: task/T193-windows-installer-signing-and-packages
depends_on: [T204]
adrs: []
feature: "[[Windows]]"
tutorial: ""
tags: [task, windows]
---

# T193 Windows installer, signing and packages

## Goal

A tagged release publishes, for Windows, a signed per-user MSI that
associates `.draw` files, a signed portable zip, and the winget and
Scoop manifests. The build is hardened and needs no runtime to install.

## Known facts (2026-11-24)

- Owner's decisions (2026-11-24, [[Windows port proposal]] §8a):
  installer with the `.draw` association from the first release; signed
  from the first release; `x86_64` only, ARM later.
- Installer (proposal §5): a per-user MSI built with WiX that installs to
  `%LOCALAPPDATA%\Programs\draw` with no administrator prompt, adds the
  Start menu entry, registers a ProgId under `HKCU\Software\Classes` with
  the icon and the `open` verb `"draw.exe" "%1"`, and uninstalls
  cleanly. `draw FILE.draw` already opens a file. WiX v4+ is licensed
  under the OSI-approved Microsoft Reciprocal License (MS-RL) and is
  used solely as an out-of-process CI build tool (`wix build`) to
  produce the `.msi`; it is not linked into `draw.exe`.
- **Signing** (checked 2026-11-24): Azure Artifact Signing takes
  individual developers only in the USA and Canada, so not the owner.
  **SignPath Foundation** (proposed) signs open-source projects for
  free from GitHub Actions; Windows then shows SignPath Foundation as
  the publisher; it asks for MFA on GitHub and SignPath and an OSI
  licence (draw is MIT). Fallback: an OV certificate from a commercial
  CA with cloud signing, which shows the owner's name, for a yearly fee.
  **Owner step before this task can finish**: apply to SignPath
  Foundation (or buy the OV certificate) and add the secrets to the
  repository. Signing runs only in the release workflow.
- Hardening (proposal §3.10): static CRT (`+crt-static`), Control Flow
  Guard, `/CETCOMPAT`, for the Windows target in `.cargo/config.toml`.
  The release profile stays (fat LTO, `panic = "abort"`).
- The PDB is kept as a CI artifact of the release, not in the packages,
  like `draw.debug` on Linux.
- Icon: an `.ico` made from the existing artwork
  (`packaging/` icons) and a `.rc` compiled by `rc.exe` from `build.rs`
  when building on Windows.
- The binary limit of [[ADR-T82-1 Shipped binary limit of 20 MiB]]
  applies to `draw.exe`.

## Spec

- **AC-1** — `draw.exe` is hardened and self-contained: CFG and CET
  flags in the PE headers, no `vcruntime`/`ucrtbase` import, under
  20 MiB.
  - `.cargo/config.toml` sets `[target.x86_64-pc-windows-msvc]`
    `rustflags = ["-C", "target-feature=+crt-static", "-C", "control-flow-guard", "-C", "link-arg=/CETCOMPAT"]`.
  - Tests in `tests/packaging.rs`:
    - `cargo_config_hardens_windows_target` (cross-platform): verifies
      `.cargo/config.toml` enables `+crt-static`, `control-flow-guard`,
      and `/CETCOMPAT` for `x86_64-pc-windows-msvc` only.
    - `pe_header_parser_detects_cfg_cet_and_imports` (cross-platform):
      unit-tests the pure-Rust PE32+ parser on synthetic headers
      (Guard CF `0x4000`, `IMAGE_DEBUG_TYPE_EX_DLLCHARACTERISTICS` CET
      compat `0x0001`, and Import Directory DLL names).
    - `release_exe_has_cfg_and_cet_compat` (`#[cfg(target_os = "windows")] #[ignore]`):
      verifies `draw.exe` PE headers have `IMAGE_DLLCHARACTERISTICS_GUARD_CF`
      and `CET_COMPAT`.
    - `release_exe_imports_only_system_dlls` (`#[cfg(target_os = "windows")] #[ignore]`):
      verifies `draw.exe` imports no `vcruntime*`, `ucrtbase*`, or
      `api-ms-win-crt-*` DLLs.
    - `release_exe_is_under_the_limit` (`#[cfg(target_os = "windows")] #[ignore]`):
      verifies `draw.exe` is under 20 MiB (`ADR-T82-1`).
- **AC-2** — The MSI installs per user without an administrator,
  registers the association and the Start menu entry, and uninstall
  removes them.
  - `packaging/windows/draw.wxs` (WiX v4+): `Scope="perUser"`, installs
    `draw.exe` and `draw.ico` to `%LOCALAPPDATA%\Programs\draw`, adds
    a Start menu shortcut in `ProgramMenuFolder`, and registers
    `HKCU\Software\Classes\.draw` → `UmBender.draw.1` with
    `DefaultIcon` and `shell\open\command` `"[INSTALLFOLDER]draw.exe" "%1"`.
  - Tests in `tests/packaging.rs`:
    - `wix_manifest_installs_per_user_and_registers_draw_assoc`
      (cross-platform): verifies `packaging/windows/draw.wxs` has
      `Scope="perUser"`, `LocalAppDataFolder`, `ProgramMenuFolder`,
      `HKCU`, `.draw`, `UmBender.draw.1`, `"%1"`, and `UpgradeCode`.
    - `msi_installs_and_uninstalls_per_user` (`#[cfg(target_os = "windows")] #[ignore]`):
      runs `msiexec /i ... /qn` without elevation, verifies `draw.exe`,
      the Start menu shortcut, and the `HKCU` `.draw` registry keys,
      then runs `msiexec /x ... /qn` and verifies removal.
- **AC-3** — Opening a `.draw` file through the shell starts `draw.exe`
  with that file.
  - Test in `tests/packaging.rs`:
    - `draw_file_association_opens_draw` (`#[cfg(target_os = "windows")] #[ignore]`):
      resolves the `HKCU\Software\Classes\.draw` ProgId command and
      launches a temporary `.draw` file through the Windows shell,
      verifying `draw.exe` opens it and exits cleanly.
- **AC-4** — `draw.exe` and the MSI carry a valid signature in a release
  build.
  - `.github/workflows/release-windows.yml`: builds `x86_64-pc-windows-msvc`
    release binary, preserves `draw.pdb` as a CI artifact, builds the
    portable zip and WiX MSI, signs `draw.exe` and the `.msi` via
    SignPath Foundation using repository secrets (`SIGNPATH_API_TOKEN`,
    `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`,
    `SIGNPATH_SIGNING_POLICY_SLUG`), verifies signatures with
    `signtool verify /pa`, and runs the Windows packaging release tests.
  - Tests in `tests/packaging.rs`:
    - `release_windows_workflow_pins_shas_and_verifies_signatures`
      (cross-platform): verifies `.github/workflows/release-windows.yml`
      pins all `uses:` actions to 40-hex commit SHAs, invokes `wix build`,
      submits to SignPath, runs `signtool verify /pa`, and uploads `draw.pdb`.
    - `release_artifacts_are_signed` (`#[cfg(target_os = "windows")] #[ignore]`):
      runs `signtool verify /pa` on `draw.exe` and the `.msi`.
- **AC-5** — The winget and Scoop manifests name the release's version,
  URLs and hashes.
  - `packaging/windows/winget/UmBender.draw.yaml`,
    `packaging/windows/winget/UmBender.draw.installer.yaml`,
    `packaging/windows/winget/UmBender.draw.locale.en-US.yaml`, and
    `packaging/windows/scoop/draw.json`.
  - Test in `tests/packaging.rs`:
    - `windows_manifests_match_the_release` (cross-platform): verifies
      the winget and Scoop manifests match `Cargo.toml`'s `version`,
      point to `https://github.com/UmBender/draw/releases/download/v<version>/`,
      and contain valid 64-hex SHA-256 fields.
- **AC-6** — `draw.exe` has the icon and a version resource with the
  crate version.
  - `packaging/windows/draw.ico` (48, 128, 256 px from `packaging/icons/`)
    and `packaging/windows/draw.rc` (`ICON "draw.ico"` and `VS_VERSION_INFO`
    using `DRAW_VERSION_CSV` and `DRAW_VERSION_STR`), compiled by `build.rs`
    via `rc.exe` when `CARGO_CFG_TARGET_OS == "windows"` and
    `CARGO_CFG_TARGET_ENV == "msvc"`.
  - Tests in `tests/packaging.rs`:
    - `windows_icon_is_valid_ico_with_multiple_sizes` (cross-platform):
      parses `packaging/windows/draw.ico` and checks 48/128/256 entries.
    - `windows_rc_references_icon_and_version_macros` (cross-platform):
      checks `packaging/windows/draw.rc` embeds `draw.ico` and
      `VS_VERSION_INFO`.
    - `release_exe_has_icon_and_version` (`#[cfg(target_os = "windows")] #[ignore]`):
      verifies `draw.exe` has `RT_GROUP_ICON` and `RT_VERSION` matching
      `CARGO_PKG_VERSION`.

Manual check (the owner's friend): install the MSI, open a `.draw` file
by double click, uninstall; note what SmartScreen shows.

## Out of scope

- Windows on ARM (owner's decision 5).
- The Microsoft Store and MSIX.
- Automatic updates.

## Files owned

- `packaging/windows/**` (WiX source, `.ico`, `.rc`, winget and Scoop manifests)
- `build.rs` (the icon and version resource), `.cargo/config.toml` (new)
- `.github/workflows/release-windows.yml` (new), `scripts/release.sh`
- `tests/packaging.rs`
- `README.md` (Windows install section)
- `site/src/install.md` (Windows section of the documentation site, [[T208 Documentation site]]; owner, 2026-12-09)
- `docs/features/Windows.md` (install section), `docs/features/Linux packages.md`
  (link to the Windows packages)
- `.gitattributes` (`*.ico binary`)
- the ADRs this task writes
- this note

## Subtasks (one commit each)

- [x] spec — `docs(T193): specify the Windows packages`
- [x] tests — `test(T193): add failing tests for the Windows packages`
- [x] models — `feat(T193): add the installer and the manifests`
- [x] behaviour — `feat(T193): build, sign and publish the Windows packages`
- [x] quality — `chore(T193): pass clippy and rustfmt`
- [x] docs — `docs(T193): document installing on Windows`

## Log

- 2026-11-24 — written from the Windows port proposal.
- 2026-12-09 — `site/src/install.md` joins *Files owned*: the Windows install section goes on the documentation site too (owner decision in [[T208 Documentation site]]).
- 2026-12-14 — UNATTENDED CHOICE: checked WiX v4+ licence (MS-RL, build-time tool only); `tests/packaging.rs` keeps Linux-only tests gated per-item so cross-platform PE/ICO/manifest/workflow tests run on Linux while Windows-only MSI/signature/binary tests are `#[cfg(target_os = "windows")] #[ignore]` for the Windows release job; `build.rs` invokes `rc.exe` directly without adding a `winres` build-dependency.
- 2026-12-14 — BLOCKED (batch): `tests/ci.rs::gitattributes_keeps_lf_and_binary_goldens` fails because `packaging/windows/draw.ico` is binary and `.gitattributes` has no `*.ico binary` rule, and `.gitattributes` is outside T193's *Files owned*. Recommended fix: add `*.ico binary` to `.gitattributes` (or add `.gitattributes` to *Files owned* for T193).
- 2026-12-14 — owner: added `*.ico binary` to `.gitattributes` and added `.gitattributes` to *Files owned*; continue from the quality step.
- 2026-12-14 — quality: formatted `tests/packaging.rs`, fixed clippy lints in `build.rs` (`collapsible_if`, `expect_used`) and `tests/packaging.rs` (`too_many_lines`, `collapsible_if`, `map_unwrap_or`, `expect_used`); `scripts/check.sh` green.
- 2026-12-14 — docs: documented Windows installation in `README.md`, `site/src/install.md`, `docs/features/Windows.md`, and `docs/features/Linux packages.md`; set task status to `review`. Manual checks left for the owner: configure SignPath Foundation repository secrets (`SIGNPATH_API_TOKEN`, `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_SIGNING_POLICY_SLUG`), run the Windows release workflow, and test MSI install/uninstall + `.draw` double-click on Windows.
- 2026-12-14 — integrated into `main`.
- 2026-12-15 — back to `review`: the release workflow has never run. Done when [[T215 Unsigned rehearsal of the Windows packages]] is merged and, for AC-4, a signed release has run (needs the SignPath secrets).
