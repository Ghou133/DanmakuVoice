[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateRange(1,2147483647)][int]$RootProcessId,
    [Parameter(Mandatory)][string]$PhaseFile,
    [Parameter(Mandatory)][string]$Output,
    [ValidateRange(1,2147483647)][int]$Seconds = 180,
    [string]$StopFile,
    [switch]$Dense,
    [switch]$JsonLines # UTF-8 JSONL, one complete row per line; legacy JSON remains the default.
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'native-process-tree.ps1')
. (Join-Path $PSScriptRoot 'native-process-memory.ps1')
if (Test-Path -LiteralPath $Output) { throw 'Choose a new evidence output.' }

function Get-Phase {
    if (Test-Path -LiteralPath $PhaseFile) {
        $label = Get-Content -LiteralPath $PhaseFile -Raw
        if ($null -ne $label) { return $label.Trim() }
    }
    return 'starting'
}

function Get-ProcessStartUtc([int]$ProcessId) {
    $instance = $null
    try {
        $instance = Get-Process -Id $ProcessId -ErrorAction Stop
        return $instance.StartTime.ToUniversalTime()
    } catch {
        return $null
    } finally {
        if ($null -ne $instance) { $instance.Dispose() }
    }
}

$rootStart = Get-ProcessStartUtc $RootProcessId
if ($null -eq $rootStart) { return }
$rows = $null
if (-not $JsonLines) { $rows = [Collections.Generic.List[object]]::new() }
$stream = $null
$encoding = if ($JsonLines) { [Text.UTF8Encoding]::new($false) }
$prior = @{}
$clock = [Diagnostics.Stopwatch]::StartNew()
try {
    while ($clock.Elapsed.TotalSeconds -lt $Seconds) {
        if ($StopFile -and (Test-Path -LiteralPath $StopFile)) { break }
        $phaseStart = Get-Phase
        $all = @(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,CreationDate)
        $tree = @(Select-AuditProcessTree $all $RootProcessId)
        $now = $clock.Elapsed.TotalSeconds
        $selected = [Collections.Generic.List[object]]::new()
        foreach ($entry in $tree) {
            $id = [int]$entry.ProcessId
            if ($null -eq $entry.CreationDate) { continue }
            $process = $null
            try {
                $process = Get-Process -Id $id -ErrorAction Stop
                $start = $process.StartTime.ToUniversalTime()
                $cimStart = $entry.CreationDate.ToUniversalTime()
                # Win32_Process truncates the native timestamp to microseconds.
                if ([Math]::Abs($start.Ticks - $cimStart.Ticks) -gt [TimeSpan]::TicksPerMillisecond) { continue }
                if ($id -eq $RootProcessId -and $start.Ticks -ne $rootStart.Ticks) { continue }
                $group = if ($id -eq $RootProcessId) { 'main' } elseif ($process.ProcessName -match 'msedgewebview2') { 'webview' } elseif ($process.ProcessName -match 'python|ffmpeg') { 'tts' } else { 'other' }
                $cpu = $process.CPU
                $selected.Add([pscustomobject]@{
                    pid = $id
                    startUtc = $start
                    group = $group
                    cpuSeconds = $cpu
                    cpuSampleTime = $clock.Elapsed.TotalSeconds
                    workingSetBytes = $process.WorkingSet64
                    privateBytes = $process.PrivateMemorySize64
                    handles = $process.HandleCount
                })
            } catch {
                # A selected process can leave the tree mid-query.
                continue
            } finally {
                if ($null -ne $process) { $process.Dispose() }
            }
        }
        if ($RootProcessId -notin $selected.pid) { break }
        $privateWorkingSets = Get-AuditPrivateWorkingSet -ProcessIds @($selected | ForEach-Object { $_.pid })
        # Collector observation time, not the provider counter's measurement time.
        $privateWorkingSetSampleUtc = [DateTime]::UtcNow.ToString('o')

        $counterSamples = @()
        $gpuError = $null
        # A transient PDH failure can arrive while other GPU contexts are
        # disappearing. In dense runs allow one fresh read. Keep both times
        # and the original failure. Never copy a previous value or fill zero.
        $gpuRetry = $null
        for ($attempt = 0; $attempt -lt 2; $attempt++) {
            $started = $clock.Elapsed.TotalSeconds
            try {
                $sample = Get-Counter '\GPU Engine(*)\Utilization Percentage','\GPU Process Memory(*)\Dedicated Usage','\GPU Process Memory(*)\Shared Usage' -ErrorAction Stop
                $counterSamples = @($sample.CounterSamples)
                break
            } catch {
                if ($Dense -and $attempt -eq 0) {
                    $gpuRetry = [pscustomobject]@{
                        firstError = $_.Exception.Message
                        beganSeconds = $started
                        retrySeconds = $clock.Elapsed.TotalSeconds
                    }
                    continue
                }
                $gpuError = $_.Exception.Message
                break
            }
        }

        $processes = [Collections.Generic.List[object]]::new()
        $stableIds = [Collections.Generic.HashSet[int]]::new()
        $next = @{}
        $privateObserved = 0
        foreach ($candidate in $selected) {
            $id = $candidate.pid
            $current = Get-ProcessStartUtc $id
            # Both CIM memory and PDH counters carry PIDs, not creation times.
            # Keep only identities which survived the entire query unchanged.
            if ($null -eq $current -or $current.Ticks -ne $candidate.startUtc.Ticks) { continue }
            [void]$stableIds.Add($id)
            $identity = '{0}:{1}' -f $id, $candidate.startUtc.Ticks
            $last = $prior[$identity]
            $cpuPercent = if ($null -ne $candidate.cpuSeconds -and $null -ne $last -and
                $candidate.cpuSampleTime -gt $last.cpuSampleTime -and $candidate.cpuSeconds -ge $last.cpuSeconds) {
                ($candidate.cpuSeconds - $last.cpuSeconds) / ($candidate.cpuSampleTime - $last.cpuSampleTime) * 100
            } else { $null }
            $privateWorkingSet = $privateWorkingSets[$id]
            if ($null -ne $privateWorkingSet) { ++$privateObserved }
            $processes.Add([pscustomobject]@{
                pid = $id
                processIdentity = $identity
                processStartUtc = $candidate.startUtc.ToString('o')
                group = $candidate.group
                cpuOneCorePercent = $cpuPercent
                workingSetBytes = $candidate.workingSetBytes
                privateBytes = $candidate.privateBytes
                privateWorkingSetBytes = $privateWorkingSet
                handles = $candidate.handles
            })
            if ($null -ne $candidate.cpuSeconds) { $next[$identity] = $candidate }
        }
        if (!$stableIds.Contains($RootProcessId)) { break }
        $gpu = @(foreach ($counter in $counterSamples) {
            if ($counter.InstanceName -match '^pid_(\d+)_' -and $stableIds.Contains([int]$Matches[1])) {
                [pscustomobject]@{instance=$counter.InstanceName; counter=($counter.Path -split '\\')[-1]; value=$counter.CookedValue}
            }
        })
        $phase = Get-Phase
        if ($phase -ne $phaseStart) { $phase = 'transition' }
        $row = [pscustomobject]@{
            seconds = $now
            phase = $phase
            processes = $processes
            gpu = $gpu
            gpuError = $gpuError
            gpuRetry = $gpuRetry
            privateWorkingSetSampleUtc = $privateWorkingSetSampleUtc
            privateWorkingSetCoverage = [pscustomobject]@{observedProcesses = $privateObserved; expectedProcesses = $tree.Count}
        }
        $prior = $next
        if ($JsonLines) {
            # Open once on the first admitted sample. CreateNew also refuses a
            # path created after the early output-existence check.
            $line = ConvertTo-Json -InputObject $row -Depth 8 -Compress
            if ($null -eq $stream) {
                $path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Output)
                $stream = [IO.File]::Open($path, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::Read)
            }
            $bytes = $encoding.GetBytes($line + "`n")
            $stream.Write($bytes, 0, $bytes.Length)
            $stream.Flush()
        } else {
            $rows.Add($row)
            $rows | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $Output -Encoding UTF8
        }
        # Get-Counter can already block over a second. Avoid an additional
        # interval for the continuous driver, keeping the original default.
        if (!$Dense -or $gpuError -or $clock.Elapsed.TotalSeconds - $now -lt 0.85) {
            Start-Sleep -Seconds 1
        }
    }
} finally {
    if ($null -ne $stream) { $stream.Dispose() }
}
