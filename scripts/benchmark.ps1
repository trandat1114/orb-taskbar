# Measures startup, the collapsed orb and the expanded panel, each in a throw-away data directory.
# Usage: pwsh scripts/benchmark.ps1 [-Seconds 30] [-Runs 3]
param([int]$Seconds = 30, [int]$Settle = 10, [int]$Runs = 3)

$exe = Join-Path $PSScriptRoot '..\target\release\orb-taskbar.exe'
if (-not (Test-Path $exe)) { throw 'Build first: cargo build --release' }

function Measure-Orb([string]$Name, [string[]]$Extra) {
    $data = Join-Path ([IO.Path]::GetTempPath()) "orb-bench-$([guid]::NewGuid().ToString('N'))"
    $process = Start-Process $exe -ArgumentList (@('--data-dir', "`"$data`"") + $Extra) -PassThru
    try {
        Start-Sleep -Seconds $Settle
        $process.Refresh()
        $cpu = $process.TotalProcessorTime.TotalMilliseconds
        Start-Sleep -Seconds $Seconds
        $process.Refresh()
        $log = @(Get-Content (Join-Path $data 'orb*.log'))
        $timing = { param($message) if ("$($log -match $message)" -match 'milliseconds=([\d.]+)') { [math]::Round([double]$Matches[1]) } }
        [pscustomobject]@{
            State              = $Name
            'Ready ms'         = & $timing 'ready'
            'Panel open ms'    = & $timing 'panel opened'
            "CPU ms / $Seconds s" = [math]::Round($process.TotalProcessorTime.TotalMilliseconds - $cpu, 1)
            'Working set MB'   = [math]::Round($process.WorkingSet64 / 1MB, 1)
            'Private MB'       = [math]::Round($process.PrivateMemorySize64 / 1MB, 1)
            Threads            = $process.Threads.Count
        }
    }
    finally {
        Stop-Process -Id $process.Id -ErrorAction SilentlyContinue
        $process.WaitForExit()
        Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
    }
}

$results = foreach ($run in 1..$Runs) {
    Measure-Orb 'Collapsed' @()
    Measure-Orb 'Expanded' @('--keep-expanded')
}
$results | Sort-Object State | Format-Table -AutoSize
"Executable: $([math]::Round((Get-Item $exe).Length / 1KB)) KB"
