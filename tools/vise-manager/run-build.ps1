<#
.SYNOPSIS
Builds and verifies VISE Manager through tools/vise-manager/build.py.

.DESCRIPTION
Runs pytest, then PyInstaller (VISE-Manager.spec), then the frozen
VISE-Manager.exe --self-test smoke check. All build output goes to
D:\Temp\vise-manager-build by default (never C: or the repo).

.EXAMPLE
powershell -ExecutionPolicy Bypass -File run-build.ps1
powershell -ExecutionPolicy Bypass -File run-build.ps1 -DryRun
powershell -ExecutionPolicy Bypass -File run-build.ps1 -SkipTests
#>
[CmdletBinding()]
param(
    [string]$OutDir = "D:\Temp\vise-manager-build",
    [switch]$SkipTests,
    [switch]$SkipExe,
    [switch]$DryRun,
    [switch]$NoClean
)

$ErrorActionPreference = "Stop"
$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$env:PYTHONDONTWRITEBYTECODE = "1"

$buildArgs = @((Join-Path $scriptDir "build.py"), "--out-dir", $OutDir)
if ($SkipTests) { $buildArgs += "--skip-tests" }
if ($SkipExe) { $buildArgs += "--skip-exe" }
if ($DryRun) { $buildArgs += "--dry-run" }
if ($NoClean) { $buildArgs += "--no-clean" }

& python @buildArgs
exit $LASTEXITCODE
