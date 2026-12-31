# Points the Scoop manifest at a released zip. Run by the release workflow.
# Usage: pwsh scripts/update-bucket.ps1 -Version 0.3.0 -Zip <path>
param([Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Zip)
$ErrorActionPreference = 'Stop'

$path = Join-Path $PSScriptRoot '..\bucket\orb-taskbar.json'
$manifest = Get-Content -Raw $path | ConvertFrom-Json
$manifest.version = $Version
$download = $manifest.architecture.'64bit'
$download.url = $manifest.autoupdate.architecture.'64bit'.url.Replace('$version', $Version)
$download.hash = (Get-FileHash $Zip).Hash.ToLower()
$manifest | ConvertTo-Json -Depth 10 | Set-Content $path
