# Windows simulated-event test entrypoint for GitHub-hosted windows-latest.
#
# Assumes the workflow has already done: actions/checkout, Rust toolchain,
# and the dictionary artifact downloaded to data/kb_dict.bin (same as the
# existing build.yml windows job). This script then:
#   1. cargo build --release -p kb-ffi          (MSVC x64)
#   2. cmake configure (-A x64) + build Release (daemon, TSF DLL, IPC tests,
#      kb-win-sim harness)
#   3. ctest IPC unit tests                     (per-test timeout)
#   4. kb-win-sim runtime harness               (hard wall-clock timeout;
#      a hang is killed and reported as FAIL, never stalls the job)
# Logs land in artifacts/windows-sim/ for upload with retention-days: 1.
# Exit code is non-zero if any stage fails. Harness SKIPs (e.g. TSF profile
# activation unavailable in the runner session) are printed in the summary
# but do not fail the job; FAILs do.

[CmdletBinding()]
param(
    [string]$DictPath = "data/kb_dict.bin",
    [int]$HarnessTimeoutSec = 240,
    [switch]$SkipCargoBuild
)

$ErrorActionPreference = "Continue"
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Set-Location $RepoRoot

$LogDir = Join-Path $RepoRoot "artifacts\windows-sim"
New-Item -ItemType Directory -Force $LogDir | Out-Null
$BuildDir = Join-Path $RepoRoot "build\windows"
$Failures = @()

function Invoke-Stage {
    param([string]$Name, [scriptblock]$Body)
    Write-Host ""
    Write-Host "=== $Name ==="
    & $Body
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[FAIL] $Name (exit $LASTEXITCODE)"
        $script:Failures += $Name
    } else {
        Write-Host "[PASS] $Name"
    }
}

$DictFull = Join-Path $RepoRoot $DictPath
if (-not (Test-Path $DictFull)) {
    Write-Host "[FAIL] dictionary not found at $DictFull"
    Write-Host "The workflow must download the kb-dict artifact to data/ first (see build.yml windows job)."
    exit 1
}
Write-Host "dictionary: $DictFull ($((Get-Item $DictFull).Length) bytes)"

if (-not $SkipCargoBuild) {
    Invoke-Stage "cargo build kb-ffi" { cargo build --release -p kb-ffi }
}

Invoke-Stage "cmake configure" {
    cmake -S platforms/windows -B build/windows -A x64 `
        "-DKB_FFI_LIBRARY=$RepoRoot/target/release/kb_ffi.dll.lib"
}

Invoke-Stage "cmake build" {
    cmake --build build/windows --config Release --parallel
}

# kb-daemon.exe imports kb_ffi.dll; place it beside the exe (packaged layout).
$DaemonExe = Join-Path $BuildDir "daemon\Release\kb-daemon.exe"
$TsfDll    = Join-Path $BuildDir "tsf-dll\Release\kb_tsf.dll"
$SimExe    = Join-Path $BuildDir "Release\kb-win-sim.exe"
$FfiDll    = Join-Path $RepoRoot "target\release\kb_ffi.dll"
if ((Test-Path $DaemonExe) -and (Test-Path $FfiDll)) {
    Copy-Item $FfiDll (Join-Path (Split-Path $DaemonExe) "kb_ffi.dll") -Force
}

Invoke-Stage "ctest IPC unit tests" {
    ctest --test-dir build/windows -C Release --output-on-failure --timeout 120 2>&1 |
        Tee-Object -FilePath (Join-Path $LogDir "ctest.log")
}

Write-Host ""
Write-Host "=== kb-win-sim runtime harness (timeout ${HarnessTimeoutSec}s) ==="
$SimLog = Join-Path $LogDir "kb-win-sim.log"
$SimErr = Join-Path $LogDir "kb-win-sim.stderr.log"
$WorkDir = Join-Path $LogDir "workdir"
$simArgs = @(
    "--daemon", $DaemonExe,
    "--tsf-dll", $TsfDll,
    "--ffi-dll", $FfiDll,
    "--dict", $DictFull,
    "--workdir", $WorkDir
)
$proc = Start-Process -FilePath $SimExe -ArgumentList $simArgs -PassThru `
    -RedirectStandardOutput $SimLog -RedirectStandardError $SimErr
if (-not $proc.WaitForExit($HarnessTimeoutSec * 1000)) {
    Write-Host "[FAIL] kb-win-sim timed out after ${HarnessTimeoutSec}s; killing process tree"
    & taskkill /PID $proc.Id /T /F | Out-Null
    $Failures += "kb-win-sim timeout"
} elseif ($proc.ExitCode -ne 0) {
    Write-Host "[FAIL] kb-win-sim exit $($proc.ExitCode)"
    $Failures += "kb-win-sim"
} else {
    Write-Host "[PASS] kb-win-sim"
}
if (Test-Path $SimLog) { Get-Content $SimLog }
if ((Test-Path $SimErr) -and (Get-Item $SimErr).Length -gt 0) {
    Write-Host "--- kb-win-sim stderr ---"
    Get-Content $SimErr
}

# Belt and braces: no daemon from this build may outlive the job step.
Get-Process kb-daemon -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -eq $DaemonExe } |
    ForEach-Object {
        Write-Host "killing leftover kb-daemon pid $($_.Id)"
        Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue
    }

Write-Host ""
if ($Failures.Count -gt 0) {
    Write-Host "WINDOWS-SIM RESULT: FAIL ($($Failures -join ', '))"
    exit 1
}
Write-Host "WINDOWS-SIM RESULT: PASS"
exit 0
