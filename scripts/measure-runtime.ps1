param(
    [int]$RootProcessId,
    [ValidateRange(2, 3600)][int]$Seconds = 30,
    [ValidateRange(1, 60)][int]$IntervalSeconds = 1,
    [string]$Scenario = 'foreground-idle',
    [string]$OutputCsv,
    [switch]$FunctionsOnly
)

$ErrorActionPreference = 'Stop'

# Difference each stable process identity separately. Subtracting aggregate
# lifetime CPU loses work whenever FFmpeg or a WebView2 child exits; PID alone
# also confuses a replacement process with the prior occupant of that PID.
function Get-CpuSampleDelta([hashtable]$Previous, [object[]]$Current, [long]$PreviousUtcTicks) {
    $next = @{}
    $delta = 0.0
    foreach ($sample in $Current) {
        $next[$sample.Identity] = [double]$sample.CpuSeconds
        if ($Previous.ContainsKey($sample.Identity)) {
            $delta += [math]::Max(0.0, $sample.CpuSeconds - $Previous[$sample.Identity])
        } elseif ($sample.StartedUtcTicks -gt $PreviousUtcTicks) {
            # A child born since the prior sample contributes all its CPU.
            $delta += [double]$sample.CpuSeconds
        }
    }
    return [pscustomobject]@{ DeltaCpuSeconds = $delta; Current = $next }
}
# A counter value is usable only if all three observations agree: the
# discovered tree entry, its Get-Process handle before the query, and that
# PID's exact process start after the query. PID alone is not identity.
function Measure-PrivateWorkingSetSample([hashtable]$ProcessTree, [object[]]$CpuSamples) {
    $verified = @{}
    foreach ($sample in $CpuSamples) {
        $id = [int]$sample.ProcessId
        if (-not $ProcessTree.ContainsKey($id)) { continue }
        $created = $ProcessTree[$id].CreationDate
        if ($created -isnot [datetime]) { continue }
        $cimTicks = $created.ToUniversalTime().Ticks
        $started = [long]$sample.StartedUtcTicks
        # CIM CreationDate and Process.StartTime have different precision.
        if ([math]::Abs($cimTicks - $started) -le [TimeSpan]::TicksPerMillisecond) {
            $verified[$id] = $started
        }
    }

    $observed = 0
    $sum = [decimal]0
    $sampleUtc = $null
    if ($verified.Count -gt 0) {
        # Local observation time of the separate query, not a provider clock.
        $sampleUtc = [DateTime]::UtcNow.ToString('o')
        try {
            $counters = Get-AuditPrivateWorkingSet -ProcessIds ([int[]]$verified.Keys)
        } catch {
            # Optional metric: the normal counters still apply when CIM
            # performance data is missing, inaccessible or temporarily down.
            $counters = @{}
        }
        if ($null -ne $counters -and $counters.Count -gt 0) {
            $current = @(Get-Process -Id ([int[]]$verified.Keys) -ErrorAction SilentlyContinue)
            foreach ($process in $current) {
                $id = [int]$process.Id
                if (-not $counters.ContainsKey($id) -or $null -eq $counters[$id]) { continue }
                try {
                    if ($process.StartTime.ToUniversalTime().Ticks -ne $verified[$id]) { continue }
                    $sum += [uint64]$counters[$id] # Zero is valid when actually observed.
                    $observed++
                } catch { } # Process exited or its identity is no longer readable.
            }
        }
    }
    $expected = $ProcessTree.Count
    [pscustomobject]@{
        WorkingSetPrivateBytes = if ($expected -gt 0 -and $observed -eq $expected) { [uint64]$sum } else { $null }
        WorkingSetPrivateObservedProcesses = $observed
        WorkingSetPrivateExpectedProcesses = $expected
        WorkingSetPrivateSampleUtc = $sampleUtc
    }
}

if ($FunctionsOnly) { return }
if ($RootProcessId -le 0) { throw 'RootProcessId must identify a running application process' }
. (Join-Path $PSScriptRoot 'native-process-memory.ps1')
. (Join-Path $PSScriptRoot 'native-process-tree.ps1')
if (-not $OutputCsv) {
    $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
    $OutputCsv = Join-Path $PSScriptRoot "..\dist\measure-$Scenario-$stamp.csv"
}
$OutputCsv = [IO.Path]::GetFullPath($OutputCsv)
if (Test-Path -LiteralPath $OutputCsv) {
    throw "Refusing to overwrite measurement: $OutputCsv"
}
New-Item -ItemType Directory -Path (Split-Path -Parent $OutputCsv) -Force | Out-Null

# Resolve the full descendant tree on each sample so transient ffmpeg.exe
# subprocesses count toward the same scenario as the desktop process.
function Get-ProcessTree([int]$rootId) {
    $all = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, CreationDate)
    $tree = @{}
    foreach ($process in @(Select-AuditProcessTree $all $rootId)) {
        $tree[[int]$process.ProcessId] = $process
    }
    return $tree
}

$rows = [Collections.Generic.List[object]]::new()
$previousCpu = @{}
$previousTime = $null
$timer = [Diagnostics.Stopwatch]::StartNew()
$previousElapsed = 0.0
$rootCreationTicks = $null
$rootStartTicks = $null
$finish = (Get-Date).AddSeconds($Seconds)
do {
    $now = Get-Date
    $tree = Get-ProcessTree $RootProcessId
    if ($tree.Count -eq 0) {
        if ($rows.Count -eq 0) { throw "Process $RootProcessId is not running" }
        break
    }
    $rootCreated = $tree[$RootProcessId].CreationDate
    if ($rootCreated -isnot [datetime]) {
        if ($rows.Count -eq 0) { throw "Cannot identify root process $RootProcessId by its creation time" }
        break
    }
    $creationTicks = $rootCreated.ToUniversalTime().Ticks
    if ($null -ne $rootCreationTicks -and $creationTicks -ne $rootCreationTicks) {
        break # Do not add rows for a new process occupying the old root PID.
    }
    $processes = @(Get-Process -Id ([int[]]$tree.Keys) -ErrorAction SilentlyContinue)
    $elapsed = $timer.Elapsed.TotalSeconds
    $cpuSamples = @($processes | ForEach-Object {
        try {
            $discovered = $tree[[int]$_.Id].CreationDate
            if ($discovered -isnot [datetime]) { return }
            $started = $_.StartTime.ToUniversalTime().Ticks
            if ([math]::Abs($discovered.ToUniversalTime().Ticks - $started) -gt [TimeSpan]::TicksPerMillisecond) { return }
            [pscustomobject]@{
                Identity = "$($_.Id):$started"
                ProcessId = [int]$_.Id
                StartedUtcTicks = $started
                CpuSeconds = [double]$_.CPU
            }
        } catch { } # A child can exit between enumeration and opening its handle.
    })
    $rootIdentity = $cpuSamples | Where-Object { $_.ProcessId -eq $RootProcessId } | Select-Object -First 1
    if ($null -eq $rootIdentity -or
        [math]::Abs($creationTicks - $rootIdentity.StartedUtcTicks) -gt [TimeSpan]::TicksPerMillisecond -or
        ($null -ne $rootStartTicks -and $rootIdentity.StartedUtcTicks -ne $rootStartTicks)) {
        if ($rows.Count -eq 0) { throw "Root process $RootProcessId changed or could not be verified during sampling" }
        break
    }
    $rootCreationTicks = $creationTicks
    $rootStartTicks = $rootIdentity.StartedUtcTicks
    # Do not count a recycled child in legacy metrics just because the
    # replacement happened to share the tree snapshot's numeric PID.
    $verifiedIds = [Collections.Generic.HashSet[int]]::new()
    foreach ($sample in $cpuSamples) { [void]$verifiedIds.Add($sample.ProcessId) }
    $processes = @($processes | Where-Object { $verifiedIds.Contains($_.Id) })
    $workingBytes = ($processes | Measure-Object -Property WorkingSet64 -Sum).Sum
    $privateBytes = ($processes | Measure-Object -Property PrivateMemorySize64 -Sum).Sum
    $handles = ($processes | Measure-Object -Property Handles -Sum).Sum
    $resident = Measure-PrivateWorkingSetSample $tree $cpuSamples
    $cpuPercent = $null
    $cpuDelta = Get-CpuSampleDelta $previousCpu $cpuSamples $(if ($previousTime) { $previousTime.ToUniversalTime().Ticks } else { $now.ToUniversalTime().Ticks })
    if ($null -ne $previousTime) {
        $wallSeconds = $elapsed - $previousElapsed
        if ($wallSeconds -gt 0) {
            $cpuPercent = [math]::Round(
                $cpuDelta.DeltaCpuSeconds / $wallSeconds * 100, 2)
        }
    }
    $rows.Add([pscustomobject]@{
        Utc = $now.ToUniversalTime().ToString('o')
        Scenario = $Scenario
        ProcessCount = $processes.Count
        ProcessIds = (($processes | Select-Object -ExpandProperty Id) -join ',')
        WorkingSetBytes = [long]$workingBytes
        PrivateBytes = [long]$privateBytes
        Handles = [int]$handles
        CpuOneCorePercent = $cpuPercent
        WorkingSetPrivateBytes = $resident.WorkingSetPrivateBytes
        WorkingSetPrivateObservedProcesses = $resident.WorkingSetPrivateObservedProcesses
        WorkingSetPrivateExpectedProcesses = $resident.WorkingSetPrivateExpectedProcesses
        WorkingSetPrivateSampleUtc = $resident.WorkingSetPrivateSampleUtc
    })
    $previousCpu = $cpuDelta.Current
    $previousTime = $now
    $previousElapsed = $elapsed
    if ((Get-Date) -ge $finish) { break }
    Start-Sleep -Seconds $IntervalSeconds
} while ((Get-Date) -lt $finish)

$rows | Export-Csv -LiteralPath $OutputCsv -NoTypeInformation -Encoding UTF8
$working = $rows | Measure-Object -Property WorkingSetBytes -Average -Maximum
$private = $rows | Measure-Object -Property PrivateBytes -Average -Maximum
$completeResidentRows = @($rows | Where-Object { $null -ne $_.WorkingSetPrivateBytes })
$unavailableResidentRows = @($rows | Where-Object { $_.WorkingSetPrivateObservedProcesses -eq 0 }).Count
$privateResident = if ($completeResidentRows.Count -gt 0) {
    $completeResidentRows | Measure-Object -Property WorkingSetPrivateBytes -Average -Maximum
}
$cpu = $rows | Where-Object { $null -ne $_.CpuOneCorePercent } |
    Measure-Object -Property CpuOneCorePercent -Average -Maximum
[pscustomobject]@{
    Scenario = $Scenario
    RootProcessId = $RootProcessId
    Samples = $rows.Count
    AverageWorkingSetBytes = [long]$working.Average
    MaximumWorkingSetBytes = [long]$working.Maximum
    AveragePrivateBytes = [long]$private.Average
    MaximumPrivateBytes = [long]$private.Maximum
    AverageCpuOneCorePercent = [math]::Round($cpu.Average, 2)
    MaximumCpuOneCorePercent = [math]::Round($cpu.Maximum, 2)
    Csv = $OutputCsv
    CpuSamplingLimit = 'Child processes born and exited entirely between samples are not observable; one-core CPU percent is not normalized by logical processor count.'
    AverageWorkingSetPrivateBytes = if ($null -ne $privateResident) { [uint64]$privateResident.Average } else { $null }
    MaximumWorkingSetPrivateBytes = if ($null -ne $privateResident) { [uint64]$privateResident.Maximum } else { $null }
    WorkingSetPrivateCompleteSamples = $completeResidentRows.Count
    WorkingSetPrivatePartialSamples = $rows.Count - $completeResidentRows.Count - $unavailableResidentRows
    WorkingSetPrivateUnavailableSamples = $unavailableResidentRows
    WorkingSetPrivateSamplingLimit = 'Private resident memory requires a verified observation for every PID in the discovered process tree; incomplete rows are blank and excluded from the private resident summary. Tree, CPU and counter queries are not atomic; WorkingSetPrivateSampleUtc is local query-attempt time, not a provider timestamp.'
}
