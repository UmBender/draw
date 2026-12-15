# Runs the Windows end-to-end suite (T204).
# Usage: ./scripts/e2e.ps1 [-Update] [case-filter]
param(
    [switch]$Update,
    [string]$Case = ""
)

$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)

if ($Update) {
    $env:DRAW_UPDATE_SNAPSHOTS = "1"
}

cargo build --release --bin draw
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$testArgs = @("test", "--release", "--test", "e2e_windows", "e2e_windows_every_case", "--", "--ignored", "--nocapture", "--test-threads=1")
if ($Case -ne "") {
    $testArgs += $Case
}

cargo @testArgs
exit $LASTEXITCODE
