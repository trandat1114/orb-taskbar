# Builds the portable zip: run from any folder, nothing to install.
# Usage: pwsh scripts/package.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }

# Keep the builder's folder names, and so their user name, out of the published binary.
# This variable replaces .cargo/config.toml, hence crt-static again.
$env:CARGO_ENCODED_RUSTFLAGS = @(
    '-C', 'target-feature=+crt-static'
    "--remap-path-prefix=$cargoHome=cargo"
    "--remap-path-prefix=$root=orb"
) -join [char]0x1f
cargo build --release --manifest-path "$root\Cargo.toml" --target-dir "$root\target\package"
if ($LASTEXITCODE -ne 0) { throw 'build failed' }

$dist = "$root\target\dist"
$folder = "$dist\OrbTaskbar"
Remove-Item -Recurse -Force $dist -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$folder\data" | Out-Null
Copy-Item "$root\target\package\release\orb-taskbar.exe", "$root\README.md", "$root\LICENSE" $folder
Set-Content "$folder\data\about.txt" 'Portable mode: Orb Taskbar keeps its settings and data in this folder. Delete the folder to use %APPDATA%\OrbTaskbar and %LOCALAPPDATA%\OrbTaskbar instead.'

$zip = "$dist\orb-taskbar-$version-windows-x64-portable.zip"
Compress-Archive -Path $folder -DestinationPath $zip
# For winget: without a data folder beside it, the settings survive upgrades in %APPDATA%.
$exe = "$dist\orb-taskbar-$version-windows-x64.exe"
Copy-Item "$folder\orb-taskbar.exe" $exe
foreach ($file in $zip, $exe) { "$file"; "SHA256 $((Get-FileHash $file).Hash)" }
