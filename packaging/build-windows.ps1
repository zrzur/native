# Builds the Windows release exe and its one-click installer (local only:
# nothing is signed, uploaded or published).
#
#   powershell -ExecutionPolicy Bypass -File packaging\build-windows.ps1 [-Version 26.6.0] [-NoBuild]
#
# Exe:       $Target\release\zrzur.exe  (default target E:\zrzur-work\target-native-rel)
# Installer: $Out\Zrzur-<version>-native-windows-x64-setup.exe  (default E:\zrzur-work\release-native)
# NSIS:      a portable copy in E:\zrzur-work\tools\nsis-3.13 (copied once from
#            Tauri's NSIS cache, %LOCALAPPDATA%\tauri\NSIS-3.13; nothing is installed)
# Updates:   set $env:ZRZUR_UPDATE_FEED (https) before building to turn the
#            update notice on; without it the app never looks.
param(
    [string]$Version = "",
    [string]$Target = "E:\zrzur-work\target-native-rel",
    [string]$Out = "E:\zrzur-work\release-native",
    [string]$Nsis = "E:\zrzur-work\tools\nsis-3.13",
    [switch]$NoBuild
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

if (-not (Test-Path "$Nsis\makensis.exe")) {
    $cache = Join-Path $env:LOCALAPPDATA "tauri\NSIS-3.13"
    if (-not (Test-Path "$cache\makensis.exe")) { throw "NSIS not found: put NSIS 3.x (portable) in $Nsis" }
    New-Item -ItemType Directory -Force (Split-Path $Nsis) | Out-Null
    Copy-Item -Recurse $cache $Nsis
}

if ($Version) { $env:ZRZUR_VERSION = $Version }
if (-not $NoBuild) {
    $env:CARGO_TARGET_DIR = $Target
    Push-Location $root
    try {
        cargo build --release -p zrzur-desktop
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    } finally { Pop-Location }
}
$exe = Join-Path $Target "release\zrzur.exe"
if (-not (Test-Path $exe)) { throw "no exe at $exe" }
# the exe's version is the one the app shows and sends (identity::VERSION,
# zrzur-core PRODUCT_VERSION): the installer must carry the same one
$built = (Get-Item $exe).VersionInfo.ProductVersion
if ($Version -and $built -ne $Version) { throw "the exe is $built, not ${Version}: build again without -NoBuild" }
if (-not $Version) { $Version = $built }
if (-not $Version) { throw "no version" }
if ($Version -eq "0.1.0") { throw "the exe has no product version (0.1.0 is the crate placeholder): pass -Version" }

New-Item -ItemType Directory -Force $Out | Out-Null
$setup = Join-Path $Out "Zrzur-$Version-native-windows-x64-setup.exe"
Push-Location (Join-Path $PSScriptRoot "windows")
try {
    $viNum = ($Version -split '-')[0]
    & "$Nsis\makensis.exe" /V2 "/DVERSION=$Version" "/DVINUM=$viNum" "/DEXE=$exe" "/DOUTFILE=$setup" installer.nsi
    if ($LASTEXITCODE -ne 0) { throw "makensis failed" }
} finally { Pop-Location }

Copy-Item $exe (Join-Path $Out "zrzur.exe") -Force
$hash = (Get-FileHash -Algorithm SHA256 $setup).Hash.ToLower()
"$hash  $(Split-Path -Leaf $setup)" | Out-File -Encoding ascii (Join-Path $Out "SHA256SUMS.txt")
Get-Item $exe, $setup | Select-Object Name, Length | Format-Table -AutoSize
