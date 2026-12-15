# One command to build Zrzur for Windows: the release exe and its installer
# (packaging/build-windows.ps1 does the work). Nothing is signed, uploaded
# or published. Linux and macOS: scripts/build.sh.
#
#   powershell -ExecutionPolicy Bypass -File scripts\build.ps1            release exe + installer
#   powershell -ExecutionPolicy Bypass -File scripts\build.ps1 -Check     cargo check only
#   powershell -ExecutionPolicy Bypass -File scripts\build.ps1 -Version 26.6.0
#
# Outputs (defaults of packaging/build-windows.ps1, change with -Target / -Out):
#   exe        <Target>\release\zrzur.exe
#   installer  <Out>\Zrzur-<version>-native-windows-x64-setup.exe, <Out>\SHA256SUMS.txt
param(
    [switch]$Check,
    [string]$Version = "",
    [string]$Target = "",
    [string]$Out = "",
    [string]$Nsis = "",
    [switch]$NoBuild
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

if ($Check) {
    if ($Target) { $env:CARGO_TARGET_DIR = $Target }
    Push-Location $root
    try {
        # cargo writes its progress to stderr: not an error for PowerShell
        $ErrorActionPreference = "Continue"
        cargo check -p zrzur-desktop
        if ($LASTEXITCODE -ne 0) { throw "cargo check failed" }
    } finally { Pop-Location }
    return
}

$args2 = @{}
if ($Version) { $args2.Version = $Version }
if ($Target) { $args2.Target = $Target }
if ($Out) { $args2.Out = $Out }
if ($Nsis) { $args2.Nsis = $Nsis }
if ($NoBuild) { $args2.NoBuild = $true }
& (Join-Path $root "packaging\build-windows.ps1") @args2
