param(
    [int]$Seconds = 60,
    [string]$Name = 'AIUsageHUD'
)

$ErrorActionPreference = 'Stop'

function Get-ProcessTree([int[]]$Roots) {
    $all = @(Get-CimInstance -ClassName Win32_Process -Property ProcessId, ParentProcessId)
    $ids = New-Object 'System.Collections.Generic.HashSet[int]'
    $queue = New-Object 'System.Collections.Generic.Queue[int]'
    foreach ($r in $Roots) {
        if ($ids.Add($r)) { $queue.Enqueue($r) }
    }
    while ($queue.Count -gt 0) {
        $parent = $queue.Dequeue()
        foreach ($p in $all) {
            if ([int]$p.ParentProcessId -eq $parent -and $ids.Add([int]$p.ProcessId)) {
                $queue.Enqueue([int]$p.ProcessId)
            }
        }
    }
    return ,@($ids)
}

function Get-CpuSeconds([int[]]$Ids) {
    $map = @{}
    foreach ($id in $Ids) {
        $p = Get-Process -Id $id -ErrorAction SilentlyContinue
        if ($p -and $p.TotalProcessorTime) { $map[$id] = $p.TotalProcessorTime.TotalSeconds }
    }
    return $map
}

if ($Seconds -lt 1) {
    Write-Error 'Seconds must be 1 or more'
    exit 2
}

$roots = @(Get-Process -Name $Name -ErrorAction SilentlyContinue | ForEach-Object { $_.Id })
if ($roots.Count -eq 0) {
    Write-Error "$Name is not running"
    exit 1
}

$before = Get-CpuSeconds (Get-ProcessTree $roots)
$clock = [System.Diagnostics.Stopwatch]::StartNew()
Start-Sleep -Seconds $Seconds
$elapsed = $clock.Elapsed.TotalSeconds
$tree = Get-ProcessTree $roots
$after = Get-CpuSeconds $tree

$cpu = 0.0
foreach ($id in $after.Keys) {
    $start = 0.0
    if ($before.ContainsKey($id)) { $start = $before[$id] }
    $cpu += [Math]::Max(0.0, $after[$id] - $start)
}

$memory = 0.0
$perf = @(Get-CimInstance -ClassName Win32_PerfRawData_PerfProc_Process -Property IDProcess, WorkingSetPrivate)
foreach ($row in $perf) {
    if ($tree -contains [int]$row.IDProcess) { $memory += [double]$row.WorkingSetPrivate }
}

$cores = [Environment]::ProcessorCount
$result = [ordered]@{
    platform           = 'windows'
    seconds            = [Math]::Round($elapsed, 1)
    processes          = $tree.Count
    pids               = @($tree | Sort-Object)
    memoryMetric       = 'private-working-set'
    memoryMB           = [Math]::Round($memory / 1MB, 1)
    cpuPercentAllCores = [Math]::Round($cpu / $elapsed / $cores * 100, 3)
    cpuPercentOneCore  = [Math]::Round($cpu / $elapsed * 100, 3)
    logicalCores       = $cores
}
$result | ConvertTo-Json -Compress
