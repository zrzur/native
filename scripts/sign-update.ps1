# Signs a desktop installer for the in-app updater (decision K35): writes
# <installer>.minisig and, with -Feed, the url/sha256/signature of one
# platform in latest.json. The app refuses an installer without a good
# signature from a key in apps/desktop/keys/. Nothing is uploaded.
#
#   powershell -ExecutionPolicy Bypass -File scripts\sign-update.ps1 -File <installer> -Version 26.6.0 `
#       [-Key <secret key file>] [-PasswordFile <file>] `
#       [-Feed latest.json -Platform windows-x86_64 -Url https://…/<installer>]
#
# The secret key: -Key <file>, or $env:ZRZUR_UPDATE_KEY (the key file's text,
# for CI). An encrypted key's password: -PasswordFile <file>, or
# $env:ZRZUR_UPDATE_KEY_PASSWORD. Never commit either. docs/BUILDING.md: "Update signing".
param(
    [Parameter(Mandatory)][string]$File,
    [Parameter(Mandatory)][string]$Version,
    [string]$Key = "",
    [string]$PasswordFile = "",
    [string]$Feed = "",
    [string]$Platform = "windows-x86_64",
    [string]$Url = ""
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$base = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root "target" }
$env:CARGO_TARGET_DIR = Join-Path $base "zrzur-sign"
$manifest = Join-Path $root "tools\zrzur-sign\Cargo.toml"

# the platform is signed too: the app takes only its own system's installer
$a = @("sign", "--file", $File, "--version", $Version, "--platform", $Platform)
if ($Key) { $a += @("--key", $Key) }
if ($PasswordFile) { $a += @("--password-file", $PasswordFile) }
if ($Feed) {
    if (-not $Url) { throw "-Feed needs -Url" }
    $a += @("--feed", $Feed, "--url", $Url)
}
# cargo writes its progress to stderr: not an error for PowerShell
$ErrorActionPreference = "Continue"
cargo run --quiet --release --locked --manifest-path $manifest -- @a
if ($LASTEXITCODE -ne 0) { throw "signing failed" }
cargo run --quiet --release --locked --manifest-path $manifest -- verify --file $File --version $Version --platform $Platform --pub (Join-Path $root "apps\desktop\keys\update.pub")
if ($LASTEXITCODE -ne 0) { throw "the new signature does not check against apps/desktop/keys/update.pub" }
