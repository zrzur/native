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
# $env:ZRZUR_UPDATE_KEY_PASSWORD. Without them a window asks for the key file
# and the password is typed hidden; neither is shown, saved or sent.
# Never commit either. docs/BUILDING.md: "Update signing".
#
# Only to see whether a key is the right one (signs a small test file):
#   powershell -ExecutionPolicy Bypass -File scripts\sign-update.ps1 -Check
param(
    [string]$File = "",
    [string]$Version = "",
    [switch]$Check,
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

$trial = ""
if ($Check) {
    $trial = Join-Path ([IO.Path]::GetTempPath()) ("zrzur-key-check-" + [guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory $trial | Out-Null
    $File = Join-Path $trial "test.exe"
    Set-Content -Path $File -Value "key check" -Encoding ascii
    $Version = "0.0.1"
    $Feed = ""
}
if (-not $File -or -not $Version) { throw "-File and -Version are needed (or -Check)" }
$asked = $false
try {
if (-not $Key -and -not $env:ZRZUR_UPDATE_KEY) {
    Add-Type -AssemblyName System.Windows.Forms
    $pick = New-Object System.Windows.Forms.OpenFileDialog
    $pick.Title = "Zrzur: choose the secret update key"
    $pick.Filter = "Key files (*.key)|*.key|All files (*.*)|*.*"
    if ($pick.ShowDialog() -ne "OK") { throw "no key chosen" }
    $Key = $pick.FileName
}
if (-not $PasswordFile -and $null -eq $env:ZRZUR_UPDATE_KEY_PASSWORD) {
    $typed = Read-Host "Password of the key (hidden; Enter if it has none)" -AsSecureString
    $env:ZRZUR_UPDATE_KEY_PASSWORD = (New-Object Net.NetworkCredential("", $typed)).Password
    $asked = $true
}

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
if ($Check) { Write-Host "The key is the right one: the app accepts what it signs." -ForegroundColor Green }
}
finally {
    if ($asked) { Remove-Item Env:ZRZUR_UPDATE_KEY_PASSWORD -ErrorAction SilentlyContinue }
    if ($trial) { Remove-Item -Recurse -Force $trial -ErrorAction SilentlyContinue }
}
