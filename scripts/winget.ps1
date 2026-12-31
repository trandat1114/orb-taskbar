# Writes the winget manifests of a published release to target\winget and validates them.
# The result goes to https://github.com/microsoft/winget-pkgs as a pull request.
# Usage: pwsh scripts/winget.ps1 -Version 0.3.0
param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'

$id = 'trandat1114.OrbTaskbar'
$repository = 'https://github.com/trandat1114/orb-taskbar'
$name = "orb-taskbar-$Version-windows-x64.exe"
$release = gh release view "v$Version" --repo $repository --json assets,publishedAt | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw "no release v$Version" }
$asset = $release.assets | Where-Object name -EQ $name
if (-not $asset.digest) { throw "$name is missing from the release" }
$hash = $asset.digest.Replace('sha256:', '').ToUpper()
$date = $release.publishedAt.ToString('yyyy-MM-dd')

$folder = Join-Path (Split-Path $PSScriptRoot) "target\winget\manifests\t\trandat1114\OrbTaskbar\$Version"
New-Item -ItemType Directory -Force $folder | Out-Null

function Write-Manifest([string]$Suffix, [string]$Type, [string]$Body) {
    @"
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.$Type.1.28.0.schema.json

PackageIdentifier: $id
PackageVersion: $Version
$Body
ManifestType: $Type
ManifestVersion: 1.28.0
"@ | Set-Content (Join-Path $folder "$id$Suffix.yaml")
}

Write-Manifest '' 'version' 'DefaultLocale: en-US'

# The bare executable, not the portable zip: that one keeps its settings beside the program,
# where an upgrade could remove them.
Write-Manifest '.installer' 'installer' @"
Platform:
- Windows.Desktop
MinimumOSVersion: 10.0.22000.0
InstallerType: portable
Commands:
- orb-taskbar
ReleaseDate: $date
Installers:
- Architecture: x64
  InstallerUrl: $repository/releases/download/v$Version/$name
  InstallerSha256: $hash
"@

Write-Manifest '.locale.en-US' 'defaultLocale' @"
PackageLocale: en-US
Publisher: Trần Phú Đạt
PublisherUrl: https://github.com/trandat1114
PublisherSupportUrl: $repository/issues
PackageName: Orb Taskbar
PackageUrl: $repository
License: MIT
LicenseUrl: $repository/blob/v$Version/LICENSE
ShortDescription: Lightweight, keyboard-first floating launcher and taskbar companion for Windows 11.
Moniker: orb-taskbar
Tags:
- launcher
- rust
- taskbar
ReleaseNotesUrl: $repository/releases/tag/v$Version
"@

winget validate --manifest $folder
if ($LASTEXITCODE -ne 0) { throw 'the manifests are not valid' }
$folder
