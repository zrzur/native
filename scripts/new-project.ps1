# Starts a new project on Zrzur Core: copies a template into the workspace,
# renames it and adds it to the workspace members.
#
#   scripts/new-project.ps1 <name> [-From app|bot|cli] [-Dir apps|tools]
#
#   app  (default) apps/template: a GPUI window listing channels and messages
#   bot  crates/zrzur-core/examples/echo_bot.rs as a binary crate
#   cli  crates/zrzur-core/examples/cli_chat.rs as a binary crate
#
# Nothing is committed; check `git diff Cargo.toml` afterwards.
param(
    [Parameter(Mandatory = $true, Position = 0)][string]$Name,
    [ValidateSet('app', 'bot', 'cli')][string]$From = 'app',
    [string]$Dir = ''
)
$ErrorActionPreference = 'Stop'
if ($Name -cnotmatch '^[a-z][a-z0-9-]*$') { throw "name: lower-case letters, digits and dashes (got '$Name')" }
$root = Split-Path -Parent $PSScriptRoot
if (-not $Dir) { $Dir = if ($From -eq 'app') { 'apps' } else { 'tools' } }
$target = Join-Path $root "$Dir/$Name"
if (Test-Path $target) { throw "$Dir/$Name already exists" }
$manifestPath = Join-Path $root 'Cargo.toml'
$manifest = [IO.File]::ReadAllText($manifestPath)
if ($manifest.Contains("`"$Dir/$Name`"")) { throw "$Dir/$Name is already a member" }
New-Item -ItemType Directory -Force (Join-Path $target 'src') | Out-Null
$utf8 = New-Object Text.UTF8Encoding($false)

if ($From -eq 'app') {
    Copy-Item (Join-Path $root 'apps/template/src/main.rs') (Join-Path $target 'src/main.rs')
    $toml = [IO.File]::ReadAllText((Join-Path $root 'apps/template/Cargo.toml'))
    $toml = $toml -replace '(?m)^name = "zrzur-app-template"', "name = `"$Name`""
    $toml = $toml -replace '(?m)^description = .*', "description = `"$Name, built on Zrzur Core`""
} else {
    $example = if ($From -eq 'cli') { 'cli_chat' } else { 'echo_bot' }
    Copy-Item (Join-Path $root "crates/zrzur-core/examples/$example.rs") (Join-Path $target 'src/main.rs')
    $toml = @"
[package]
name = "$Name"
description = "$Name, built on Zrzur Core"
version.workspace = true
edition.workspace = true
license.workspace = true
publish.workspace = true

[dependencies]
zrzur-core = { path = "../../crates/zrzur-core" }
tokio = { workspace = true }
"@
}
[IO.File]::WriteAllText((Join-Path $target 'Cargo.toml'), $toml, $utf8)

# add to the workspace members (before the closing bracket of the list)
$start = $manifest.IndexOf('members = [')
$end = $manifest.IndexOf(']', $start)
$manifest = $manifest.Substring(0, $end) + "    `"$Dir/$Name`",`n" + $manifest.Substring($end)
[IO.File]::WriteAllText($manifestPath, $manifest, $utf8)

$botVar = if ($From -eq 'bot') { '$env:ZRZUR_BOT = "1"; ' } else { '' }
Write-Output @"
Created $Dir/$Name (from: $From) and added it to the workspace.

Next:
  1. Get a token: a bot's from the developer portal (Settings > Developers), or your own.
     Keep it in the environment, never in a file you commit.
  2. Run it against the local stack:
       `$env:ZRZUR_TOKEN = '...'; ${botVar}cargo run -p $Name
     (`$env:ZRZUR_API = 'https://<your server>/api' for another server)
  3. Read docs/BUILD-ON-CORE.md; edit $Dir/$Name/src/main.rs.
"@
