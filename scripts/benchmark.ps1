# Measures the collapsed orb and the expanded panel separately. Uses a throw-away data directory.
# Usage: pwsh scripts/benchmark.ps1 [-Seconds 30]
param([int]$Seconds = 30, [int]$Settle = 12)

$exe = Join-Path $PSScriptRoot '..\src\OrbTaskbar\bin\Release\net10.0-windows\OrbTaskbar.exe'
if (-not (Test-Path $exe)) { throw 'Build first: dotnet build -c Release' }

function Measure-Orb([string]$Name, [string[]]$Extra) {
    $data = Join-Path ([IO.Path]::GetTempPath()) "orb-bench-$([guid]::NewGuid().ToString('N'))"
    $process = Start-Process $exe -ArgumentList (@('--data-dir', "`"$data`"") + $Extra) -PassThru
    try {
        Start-Sleep -Seconds $Settle
        $process.Refresh()
        $cpu = $process.TotalProcessorTime.TotalMilliseconds
        Start-Sleep -Seconds $Seconds
        $process.Refresh()
        [pscustomobject]@{
            State        = $Name
            'CPU ms'     = [math]::Round($process.TotalProcessorTime.TotalMilliseconds - $cpu, 1)
            'Window s'   = $Seconds
            'WorkingSet MB' = [math]::Round($process.WorkingSet64 / 1MB, 1)
            'Private MB' = [math]::Round($process.PrivateMemorySize64 / 1MB, 1)
            Threads      = $process.Threads.Count
        }
    }
    finally {
        Stop-Process -Id $process.Id -ErrorAction SilentlyContinue
        $process.WaitForExit()
        Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
    }
}

@(
    Measure-Orb 'Collapsed' @()
    Measure-Orb 'Expanded' @('--keep-expanded')
) | Format-Table -AutoSize
