# Deterministic regression. All Windows process/counter/time reads are mocked.
# No application, process provider, OBS, network, or physical device is used.
$ErrorActionPreference = 'Stop'

function Assert-Sample($Condition, [string]$Message) {
    if (-not $Condition) { throw $Message }
}

function New-RawMemoryRow([int]$Id, $Bytes) {
    [pscustomobject]@{ IDProcess = $Id; WorkingSetPrivate = $Bytes }
}

& {
    . (Join-Path $PSScriptRoot 'native-process-memory.ps1')

    $created = [DateTime]::Parse('2026-10-06T18:19:00Z').ToUniversalTime()
    $mock = @{
        CounterCalls = [Collections.Generic.List[object]]::new()
        RawRows = @()
        FailCounter = $false
        Runtime = $false
        RuntimeIndex = 0
        Clock = $created
        ProcessTree = @(
            [pscustomobject]@{ ProcessId = 11; ParentProcessId = 1; CreationDate = $created }
            [pscustomobject]@{ ProcessId = 12; ParentProcessId = 11; CreationDate = $created.AddSeconds(1) }
            [pscustomobject]@{ ProcessId = 999; ParentProcessId = 1; CreationDate = $created }
        )
    }

    function Get-CimInstance {
        [CmdletBinding()]
        param(
            [Parameter(Position = 0)][string]$ClassName,
            [string[]]$Property,
            [string]$Filter
        )
        switch ($ClassName) {
            'Win32_Process' {
                if (-not $mock.Runtime) { throw 'Unexpected process query in a counter-only case' }
                if ($mock.RuntimeIndex -eq 6) {
                    # The next tree snapshot reuses the root PID. No seventh row belongs here.
                    return [pscustomobject]@{ ProcessId = 11; ParentProcessId = 1; CreationDate = $created.AddMinutes(2) }
                }
                return $mock.ProcessTree
            }
            'Win32_PerfRawData_PerfProc_Process' {}
            default { throw "Unexpected mocked CIM class: $ClassName" }
        }

        $requested = [int[]]@(
            [regex]::Matches($Filter, '\bIDProcess\s*=\s*(\d+)\b', 'IgnoreCase') |
                ForEach-Object { [int]$_.Groups[1].Value }
        )
        $mock.CounterCalls.Add([pscustomobject]@{
            Ids = $requested
            Filter = $Filter
            Property = $Property
            ErrorAction = $PSBoundParameters['ErrorAction']
        })
        if ($mock.FailCounter) { throw 'Synthetic raw counter unavailable' }

        # Deliberately return unrelated rows even when WQL is correctly scoped.
        if (-not $mock.Runtime) { return $mock.RawRows }
        $sample = $mock.RuntimeIndex
        $mock.RuntimeIndex++
        switch ($sample) {
            0 { New-RawMemoryRow 11 ([uint64]400); New-RawMemoryRow 12 ([uint64]0) }
            1 { New-RawMemoryRow 11 ([uint64]900) }
            2 { throw 'Synthetic raw counter unavailable' }
            3 { New-RawMemoryRow 11 ([uint64]0); New-RawMemoryRow 12 ([uint64]0) }
            4 { New-RawMemoryRow 11 ([uint64]100); New-RawMemoryRow 12 ([uint64]1MB) }
            5 { New-RawMemoryRow 11 ([uint64]100) }
            default { throw "Unexpected extra runtime sample: $sample" }
        }
        New-RawMemoryRow 999 ([uint64]10MB)
    }

    function Get-Process {
        [CmdletBinding()]
        param([int[]]$Id)
        if (-not $mock.Runtime) { throw 'Unexpected process read' }
        foreach ($procId in $Id) {
            $source = $mock.ProcessTree | Where-Object ProcessId -eq $procId
            if (-not $source) { throw "Unexpected process ID: $procId" }
            $start = $source.CreationDate
            if ($mock.RuntimeIndex -eq 5 -and $procId -eq 12) {
                # PID 12 was reused after the fifth counter query, while
                # the sixth tree snapshot still has its old creation time.
                $start = $start.AddMinutes(1)
            }
            [pscustomobject]@{
                Id = $procId
                ProcessName = 'deterministic-test-fixture'
                StartTime = $start
                WorkingSet64 = [long]3000
                PrivateMemorySize64 = [long]4500
                Handles = 10
                CPU = [double]0
            }
        }
    }

    function Get-Date { $mock.Clock }
    function Start-Sleep {
        param([int]$Seconds)
        $mock.Clock = $mock.Clock.AddSeconds($Seconds)
    }

    $mock.RawRows = @(
        (New-RawMemoryRow 11 ([uint64]4096))
        (New-RawMemoryRow 12 ([uint64]0))
        [pscustomobject]@{ IDProcess = 13 } # Unsupported, not zero
        (New-RawMemoryRow 14 ([int64]-1))
        (New-RawMemoryRow 15 ([uint64]100))
        (New-RawMemoryRow 15 ([uint64]200)) # Ambiguous PID row
        (New-RawMemoryRow 17 ([uint64]::MaxValue))
        (New-RawMemoryRow 999 ([uint64]1MB))
        (New-RawMemoryRow 0 ([uint64]1GB)) # A provider aggregate is not PID 0
    )
    $map = Get-AuditPrivateWorkingSet -ProcessIds ([int[]]@(11, 12, 13, 14, 15, 16, 17, 11, 0, -1))
    Assert-Sample ($map -is [hashtable]) 'Expected one PID-keyed hashtable'
    Assert-Sample ($map[11] -eq 4096) 'Value for selected process was not preserved'
    Assert-Sample ($map.ContainsKey(12) -and $null -ne $map[12] -and $map[12] -eq 0) 'Zero private residency was treated as missing'
    foreach ($id in 13, 14, 15, 17) {
        Assert-Sample ($map.ContainsKey($id) -and $null -eq $map[$id]) "Invalid or ambiguous counter for PID $id was used"
    }
    foreach ($id in 16, 999, 0, -1) {
        Assert-Sample (-not $map.ContainsKey($id)) "An unobserved or out-of-scope PID entered the map: $id"
    }
    Assert-Sample ($mock.CounterCalls.Count -eq 1) 'Small request did not use one scoped counter query'
    $query = $mock.CounterCalls[0]
    Assert-Sample ((($query.Ids | Sort-Object) -join ',') -eq '11,12,13,14,15,16,17') 'WQL was not scope-limited to the requested unique IDs'
    Assert-Sample ((@($query.Property | Sort-Object) -join ',') -eq 'IDProcess,WorkingSetPrivate') 'Unexpected raw counter properties'
    Assert-Sample ($query.ErrorAction -eq 'Stop') 'Provider errors need to reach the helper failure branch'

    $mock.CounterCalls.Clear()
    $empty = Get-AuditPrivateWorkingSet -ProcessIds ([int[]]@(0, -1))
    Assert-Sample ($empty.Count -eq 0 -and $mock.CounterCalls.Count -eq 0) 'No valid PIDs must not query a provider aggregate'

    $mock.FailCounter = $true
    $unavailable = Get-AuditPrivateWorkingSet -ProcessIds ([int[]]@(11, 12))
    Assert-Sample ($unavailable.Count -eq 0 -and $mock.CounterCalls.Count -eq 1) 'CIM failure was reported as observation or skipped the query'
    $mock.FailCounter = $false

    $mock.CounterCalls.Clear()
    $mock.RawRows = @()
    $manyIds = [int[]](100..164)
    $none = Get-AuditPrivateWorkingSet -ProcessIds $manyIds
    Assert-Sample ($none.Count -eq 0 -and $mock.CounterCalls.Count -eq 3) 'Large scope did not use bounded queries'
    $actual = @(foreach ($batch in $mock.CounterCalls) {
        Assert-Sample ($batch.Ids.Count -le 32) 'WQL exceeded the bounded query size'
        $batch.Ids
    })
    Assert-Sample (($actual -join ',') -ceq ($manyIds -join ',')) 'WQL batches omitted, repeated, or admitted an unrequested PID'

    # Full runtime CLI consumer, with deterministic clock and scratch output.
    # Sample complete, partial, unavailable, measured zero, and immediate PID reuse.
    $mock.CounterCalls.Clear()
    $mock.Runtime = $true
    $scratch = Join-Path ([IO.Path]::GetTempPath()) ("danmakuvoice-memory-test-" + [Guid]::NewGuid().ToString('N'))
    $csv = Join-Path $scratch 'runtime.csv'
    New-Item -ItemType Directory -Path $scratch | Out-Null
    try {
        $measureArgs = @{
            RootProcessId = 11; Seconds = 7; IntervalSeconds = 1
            Scenario = 'fixture-memory'; OutputCsv = $csv
        }
        $summary = & (Join-Path $PSScriptRoot 'measure-runtime.ps1') @measureArgs
        $rows = @(Import-Csv -LiteralPath $csv)
        Assert-Sample ($rows.Count -eq 6 -and $summary.Samples -eq 6) 'Runtime collected a row for a reused root PID'
        Assert-Sample ($mock.RuntimeIndex -eq 6 -and $mock.CounterCalls.Count -eq 6) 'Runtime bypassed the mocked raw counter'
        foreach ($entry in $mock.CounterCalls[0..4]) {
            Assert-Sample ((($entry.Ids | Sort-Object) -join ',') -eq '11,12') 'Runtime counter included an unrelated PID'
        }
        Assert-Sample (($mock.CounterCalls[5].Ids -join ',') -ceq '11') 'Runtime queried a recycled PID from an older tree snapshot'
        Assert-Sample (($rows.WorkingSetPrivateBytes -join ',') -ceq '400,,,0,,') 'CSV conflated missing/partial and real zero private residency'
        Assert-Sample (($rows.WorkingSetPrivateExpectedProcesses -join ',') -ceq '2,2,2,2,2,2') 'CSV lost process-tree coverage denominator'
        Assert-Sample (($rows.WorkingSetPrivateObservedProcesses -join ',') -ceq '2,1,0,2,1,1') 'CSV lost actual private residency coverage'
        Assert-Sample (($rows.WorkingSetBytes -join ',') -ceq '6000,6000,6000,6000,6000,3000') 'Legacy resident working set includes a recycled child'
        Assert-Sample (($rows.PrivateBytes -join ',') -ceq '9000,9000,9000,9000,9000,4500') 'Legacy private committed bytes include a recycled child'
        Assert-Sample (
            $summary.WorkingSetPrivateCompleteSamples -eq 2 -and
            $summary.WorkingSetPrivatePartialSamples -eq 3 -and
            $summary.WorkingSetPrivateUnavailableSamples -eq 1
        ) 'Summary mislabeled private resident coverage'
        Assert-Sample (
            $summary.AverageWorkingSetPrivateBytes -eq 200 -and $summary.MaximumWorkingSetPrivateBytes -eq 400
        ) 'Summary counted a partial row as complete or dropped the measured zero'
    } finally {
        if (Test-Path -LiteralPath $csv) { Remove-Item -LiteralPath $csv }
        Remove-Item -LiteralPath $scratch
    }
}

Write-Output 'Native memory counter and runtime CSV regressions passed with mocked providers only.'
