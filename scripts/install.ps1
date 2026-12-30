# Lowkey installer for Windows (x64).
#   irm https://raw.githubusercontent.com/ivedmohan/lowkey/main/scripts/install.ps1 | iex
# Env: $env:LOWKEY_VERSION = "vX.Y.Z" pins a release (default: latest). $env:LOWKEY_DRY_RUN = "1" prints URLs only.
#
# The installer is not code-signed yet, so Windows SmartScreen may show "Windows protected your PC"
# when it runs. Click "More info" -> "Run anyway". That warning is about the missing signature and
# publisher reputation, not about anything the installer was seen doing.
$ErrorActionPreference = 'Stop'
$Repo = 'ivedmohan/lowkey'
$Dry = [bool]$env:LOWKEY_DRY_RUN

$Tag = $env:LOWKEY_VERSION
if (-not $Tag) {
    try {
        $rel = Invoke-RestMethod -UseBasicParsing "https://api.github.com/repos/$Repo/releases/latest"
        $Tag = $rel.tag_name
    } catch {
        if (-not $Dry) { throw "Could not find the latest Lowkey release; set `$env:LOWKEY_VERSION = 'vX.Y.Z'" }
        $Tag = 'v0.1.0'; Write-Host "(dry run: no published release found, assuming $Tag)"
    }
}
if (-not $Tag.StartsWith('v')) { $Tag = "v$Tag" }
$Ver = $Tag.Substring(1)

# Asset name follows tauri-action's NSIS default. Assumed, not observed: CHECK AGAINST THE FIRST REAL RELEASE.
$Asset = "Lowkey_${Ver}_x64-setup.exe"
$Url = "https://github.com/$Repo/releases/download/$Tag/$Asset"

Write-Host "Lowkey $Tag for Windows x64"
if ($Dry) {
    Write-Host "would fetch: $Url"
    Write-Host "would fetch: $Url.sha256 (optional checksum)"
    return
}

$Out = Join-Path $env:TEMP $Asset
Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $Out
Write-Host "downloaded $Url"

$want = $null
# GitHub serves release files as octet-stream, so save to disk instead of reading .Content (bytes on PS 5.1).
try {
    Invoke-WebRequest -UseBasicParsing -Uri "$Url.sha256" -OutFile "$Out.sha256"
    $want = ((Get-Content -Raw "$Out.sha256").Trim() -split '\s+')[0]
} catch { }
if ($want) {
    $got = (Get-FileHash -Algorithm SHA256 $Out).Hash.ToLower()
    if ($want.ToLower() -ne $got) { throw "sha256 mismatch for $Asset (expected $want, got $got)" }
    Write-Host "sha256 verified: $got"
} else {
    Write-Host "no $Asset.sha256 published for $Tag; checksum NOT verified (download was over HTTPS from GitHub)"
}

$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if ($admin) {
    Start-Process -FilePath $Out -ArgumentList '/S' -Wait
    Write-Host "installed Lowkey silently (NSIS /S)"
} else {
    Write-Host "not elevated: opening the installer, follow its prompts"
    Start-Process -FilePath $Out -Wait
}
Remove-Item $Out, "$Out.sha256" -ErrorAction SilentlyContinue
Write-Host "next: start Lowkey from the Start menu; it lives in the tray. Hold Ctrl+Win to talk."
