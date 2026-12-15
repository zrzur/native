# Builds zrzur-ffi (release) and regenerates the Kotlin, Swift and Python
# bindings into crates/zrzur-ffi/bindings/ from the built library (UniFFI
# "library mode": the interface is read from the library's metadata, so the
# bindings always match the binary).
#
#   pwsh crates/zrzur-ffi/scripts/gen-bindings.ps1            # build + generate
#   pwsh crates/zrzur-ffi/scripts/gen-bindings.ps1 -NoBuild   # generate only
#
# The target dir defaults to E:/zrzur-work/core-target (never on C:, never the
# desktop app's target). Builds at low priority so the shared build loop keeps
# the CPU.
param(
    [switch]$NoBuild,
    [string]$TargetDir = $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'E:/zrzur-work/core-target' })
)
$ErrorActionPreference = 'Stop'
$crate = Split-Path -Parent $PSScriptRoot
$env:CARGO_TARGET_DIR = $TargetDir
Push-Location $crate
try {
    if (-not $NoBuild) {
        cmd /c "start /low /b /wait cargo build --release --lib"
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
        cmd /c "start /low /b /wait cargo build --release --features bindgen --bin uniffi-bindgen"
        if ($LASTEXITCODE -ne 0) { throw "bindgen build failed" }
    }
    $lib = Join-Path $TargetDir 'release/zrzur_ffi.dll'
    $bindgen = Join-Path $TargetDir 'release/uniffi-bindgen.exe'
    foreach ($lang in 'kotlin', 'swift', 'python') {
        $out = Join-Path $crate "bindings/$lang"
        if (Test-Path $out) { Remove-Item -Recurse -Force $out }
        & $bindgen generate --library $lib --language $lang --out-dir $out --no-format
        if ($LASTEXITCODE -ne 0) { throw "uniffi-bindgen $lang failed" }
    }
    Get-ChildItem -Recurse (Join-Path $crate 'bindings') -File | Select-Object FullName, Length
} finally {
    Pop-Location
}



