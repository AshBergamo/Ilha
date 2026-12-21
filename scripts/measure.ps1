#requires -Version 7.2
# Diagnostic windows run on a separate Win32 desktop and exit after 12 seconds.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Executable,
    [ValidateRange(1,10)][int]$Rounds = 3
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$binary = Get-Item -LiteralPath $Executable
if (!$IsWindows -or $binary.Name -notin 'ilha.exe','Obsidiana.exe') { throw 'Select a Windows candidate.' }
$cores = [Environment]::ProcessorCount
$session = (Get-Process -Id $PID).SessionId
$dwm = Get-Process -Name dwm -ErrorAction SilentlyContinue | Where-Object SessionId -eq $session | Select-Object -First 1
function Read-Counters($Process) {
    $filter = @()
    if ($Process) { $filter += "Name LIKE 'pid_$($Process.Id)_%'" }
    if ($dwm) { $filter += "Name LIKE 'pid_$($dwm.Id)_%'" }
    $engines = @{}
    if ($filter.Count) {
        try {
            $rows = Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine -Filter ($filter -join ' OR ') -OperationTimeoutSec 2
            foreach ($row in $rows) {
                $engines[$row.Name] = $row
            }
        } catch { Write-Warning 'GPU counters unavailable.' }
    }
    $cpu = Get-CimInstance Win32_PerfRawData_PerfOS_Processor -Filter "Name='_Total'" -OperationTimeoutSec 2
    if ($Process) { $Process.Refresh() }
    @{
        Cpu = $cpu
        Gpu = $engines
        Seconds = if ($Process) { $Process.TotalProcessorTime.TotalSeconds }
        Time = [Diagnostics.Stopwatch]::GetTimestamp()
    }
}
function Get-BusiestEngine($Start,$End,$Process) {
    if (!$Process) { return }
    $times = foreach ($name in $Start.Keys) {
        if (!$name.StartsWith("pid_$($Process.Id)_") -or !$End.ContainsKey($name)) { continue }
        $a = $Start[$name]
        $b = $End[$name]
        $dt = [double]$b.Timestamp_Sys100NS - $a.Timestamp_Sys100NS
        $busy = [double]$b.UtilizationPercentage - $a.UtilizationPercentage
        if ($dt -gt 0 -and $busy -ge 0 -and $busy -le $dt) { 100 * $busy / $dt }
    }
    if ($null -ne $times) { [math]::Round(($times | Measure-Object -Maximum).Maximum,4) }
}

# Raw samples in 100 ns units, with the CPU counter measuring idle time.
$null = Read-Counters $null
$modes = 'closed','compacta','painel','oculta'
for ($i = 0; $i -lt $Rounds; $i++) {
    for ($j = 0; $j -lt $modes.Count; $j++) {
        $mode = $modes[($i + $j) % $modes.Count]
        $p = $null
        if ($mode -ne 'closed') {
            $p = Start-Process -FilePath $binary.FullName -ArgumentList @('--diagnostico-repouso',$mode) -WindowStyle Hidden -PassThru
        }
        Start-Sleep -Milliseconds 1800
        if ($p -and $p.HasExited) { throw "Diagnostic did not start for $mode." }
        $a = Read-Counters $p
        Start-Sleep -Seconds 7
        $b = Read-Counters $p
        $seconds = ($b.Time - $a.Time) / [Diagnostics.Stopwatch]::Frequency
        $elapsed = [double]$b.Cpu.Timestamp_Sys100NS - $a.Cpu.Timestamp_Sys100NS
        $idle = [double]$b.Cpu.PercentProcessorTime - $a.Cpu.PercentProcessorTime
        if ($elapsed -le 0 -or $idle -lt 0 -or $idle -gt $elapsed) { throw 'Invalid CPU counters.' }
        if ($p -and $p.HasExited) { throw "Incomplete diagnostic for $mode." }
        $sample = [pscustomobject]@{
            Round = $i + 1
            Mode = $mode
            Seconds = [math]::Round($seconds,3)
            TotalCpuPct = [math]::Round(100 * (1 - $idle / $elapsed),2)
            DwmGpuPct = Get-BusiestEngine $a.Gpu $b.Gpu $dwm
            AppCpuPct = if ($p) { [math]::Round(100 * ($b.Seconds - $a.Seconds) / ($cores * $seconds),4) }
            AppGpuPct = Get-BusiestEngine $a.Gpu $b.Gpu $p
            WorkingMiB = if ($p) { [math]::Round($p.WorkingSet64 / 1MB,2) }
            PrivateMiB = if ($p) { [math]::Round($p.PrivateMemorySize64 / 1MB,2) }
        }
        if ($p -and (!$p.WaitForExit(9000) -or $p.ExitCode)) { throw "Diagnostic failed for $mode." }
        $sample
    }
}
