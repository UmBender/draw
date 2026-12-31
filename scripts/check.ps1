# Runs the quality gates of scripts/check.sh on Windows
# (docs/process/Quality Gates.md, ADR-T187-7). Stops at the first failure.
# Same gates and commands as check.sh, minus the Linux-only ones
# (clippy-windows, compile-fail) and the systemd-run caps (ADR-T187-6);
# tests/ci.rs fails when the two lists differ.
# Usage: scripts/check.ps1 [-Fuzz]
param([switch]$Fuzz)

$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

# gate NAME { COMMAND }: runs one step and stops the script when it fails.
function gate {
    param([string]$Name, [scriptblock]$Command)
    Write-Host "`n==> $Name"
    & $Command
    if ($LASTEXITCODE -ne 0) {
        [Console]::Error.WriteLine("check.ps1: $Name failed")
        exit $LASTEXITCODE
    }
}

gate 'format' { cargo fmt --all '--' --check }
gate 'clippy' { cargo clippy --workspace --all-targets '--' -D warnings }
gate 'clippy-pdf' { cargo clippy -p draw --features pdf --all-targets '--' -D warnings }
gate 'tests' { cargo test --workspace --all-targets --no-fail-fast }
gate 'tests-pdf' { cargo test -p draw --features pdf --lib '--' pdf }
$env:RUSTDOCFLAGS = '-D warnings'
gate 'docs' { cargo doc --workspace --no-deps }
Remove-Item Env:RUSTDOCFLAGS

if ($Fuzz) {
    if (Test-Path tests/fuzz.rs) {
        $env:PROPTEST_CASES = '20000'
        gate 'fuzz (20000 cases)' { cargo test --release --test fuzz }
        Remove-Item Env:PROPTEST_CASES
    } else {
        Write-Host "`n==> fuzz skipped: tests/fuzz.rs does not exist yet"
    }
}

Write-Host "`nAll checks passed."
