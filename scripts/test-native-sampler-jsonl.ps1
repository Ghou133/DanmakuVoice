# JSON and opt-in JSONL via the real sampler CLI; every counter/process/wait
# provider is a local fixture. Does not inspect or launch any live process.
$ErrorActionPreference = 'Stop'

function Assert-Sampler([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
}

function Get-Process {
    [CmdletBinding()]
    param([int]$Id)
    if ($Id -ne 11) { throw "Unexpected fixture PID $Id" }
    if ($state.MissingRoot) { throw 'missing fixture root' }
    $proc = [pscustomobject]@{
        StartTime = $birth; ProcessName = 'fixture'; CPU = [double]$state.Index
        WorkingSet64 = 2048; PrivateMemorySize64 = 4096; HandleCount = 1
    }
    Add-Member -InputObject $proc -MemberType ScriptMethod -Name Dispose -Value {}
    $proc
}

function Get-CimInstance {
    [CmdletBinding()]
    param([Parameter(Position = 0)][string]$ClassName, [string[]]$Property, [string]$Filter)
    switch ($ClassName) {
        'Win32_Process' {
            if ($state.Index -eq $state.Count) { return }
            [pscustomobject]@{ ProcessId = 11; ParentProcessId = 1; CreationDate = $birth }
        }
        'Win32_PerfRawData_PerfProc_Process' {
            if ($Filter -ne 'IDProcess = 11') { throw "Unexpected fixture filter $Filter" }
            if ($state.Index -eq 1) { return }
            [pscustomobject]@{ IDProcess = 11; WorkingSetPrivate = [long]($state.Index * 1024) }
        }
        default { throw "Unexpected fixture provider $ClassName" }
    }
}

function Get-Counter {
    [CmdletBinding()]
    param([Parameter(Position = 0)][string[]]$Counter)
    if ($state.TestRetry -and $state.Index -eq 2) {
        $state.Calls++
        if ($state.Calls -eq 1) { throw 'transient PDH error' }
        return [pscustomobject]@{ CounterSamples = @(
            [pscustomobject]@{InstanceName='pid_11_luid_a';Path='\GPU Engine()\Utilization Percentage';CookedValue=3.25}
            [pscustomobject]@{InstanceName='pid_22_luid_a';Path='\GPU Engine()\Utilization Percentage';CookedValue=12}
        )}
    }
    if ($state.Collision) { [IO.File]::WriteAllText($state.Output, 'untouched') }
    if ($state.Index -eq 1) { throw "fictional first line`r`nfictional second line" }
    [pscustomobject]@{ CounterSamples = @() }
}

function Read-SharedBytes([string]$Path) {
    $input = [IO.File]::Open($Path, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
    $buffer = [IO.MemoryStream]::new()
    try {
        $input.CopyTo($buffer)
        ,$buffer.ToArray()
    } finally {
        $buffer.Dispose()
        $input.Dispose()
    }
}

function Start-Sleep {
    param([int]$Seconds)
    Assert-Sampler ($Seconds -eq 1) 'Sampler wait changed'
    $state.Index++
    if (!$state.JsonLines) { return }
    $bytes = Read-SharedBytes $state.Output
    Assert-Sampler ($bytes[0] -eq 123 -and $bytes[-1] -eq 10) 'UTF-8 row must start with { (no BOM) and end with LF'
    $body = [Text.UTF8Encoding]::new($false,$true).GetString($bytes)
    Assert-Sampler ($body.StartsWith($state.Prefix, [StringComparison]::Ordinal)) 'The old evidence prefix was modified'
    $delta = $body.Substring($state.Prefix.Length)
    Assert-Sampler (([regex]::Matches($delta, '\n')).Count -eq 1) 'Sampler did not flush exactly one new line before next wait'
    $row = ConvertFrom-Json -InputObject $delta
    Assert-Sampler ($row.phase -ceq $label -and $row.processes.Count -eq 1) 'JSONL lost Unicode phase or nested schema'
    $state.Prefix = $body
}

$birth = [DateTime]::new(2026,1,1,0,0,0,[DateTimeKind]::Utc).AddTicks(7)
$label = [string][char]0x6E56 + [char]0x9762
$state = @{ Index = 0; Count = 4; JsonLines = $false; Prefix = ''; Output = ''; Collision = $false; MissingRoot = $false }
$testRoot = Join-Path ([IO.Path]::GetTempPath()) ('dv-sampler-jsonl-' + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($testRoot)
$sampler = Join-Path $PSScriptRoot 'sample-native-performance.ps1'
$json = Join-Path $testRoot 'legacy.json'
$jsonl = Join-Path $testRoot 'observations.jsonl'
$collision = Join-Path $testRoot 'collision.jsonl'
$noRoot = Join-Path $testRoot 'no-root.jsonl'
$dense = Join-Path $testRoot 'dense.jsonl'
$phase = Join-Path $testRoot 'phase.txt'
try {
    Set-Content -LiteralPath $phase -Value $label -Encoding UTF8
    $params = @{ RootProcessId = 11; Seconds = 30; PhaseFile = $phase }
    & $sampler @params -Output $json
    $legacy = ConvertFrom-Json -InputObject (Get-Content -LiteralPath $json -Raw)
    Assert-Sampler ($state.Index -eq 4 -and $legacy.Count -eq 4) 'Default JSON collector did not preserve array output'

    $state.Index = 0
    $state.Output = $jsonl
    $state.JsonLines = $true
    & $sampler @params -Output $jsonl -JsonLines
    $lines = [IO.File]::ReadAllLines($jsonl)
    Assert-Sampler ($state.Index -eq 4 -and $lines.Count -eq 4) 'JSONL rows lost or duplicated'
    $observations = @($lines | ForEach-Object { ConvertFrom-Json -InputObject $_ })
    foreach ($i in 0..3) {
        $a = $legacy[$i]
        $b = $observations[$i]
        Assert-Sampler ($a.phase -ceq $b.phase -and $a.gpuError -ceq $b.gpuError) 'Formats disagree on phase or counter failure'
        Assert-Sampler ($a.processes[0].processIdentity -ceq $b.processes[0].processIdentity) 'Formats disagree on process identity'
        Assert-Sampler ($a.processes[0].privateWorkingSetBytes -eq $b.processes[0].privateWorkingSetBytes) 'Formats disagree on private-resident counter'
        Assert-Sampler ($a.privateWorkingSetCoverage.observedProcesses -eq $b.privateWorkingSetCoverage.observedProcesses) 'Formats disagree on coverage'
    }
    Assert-Sampler ($observations[0].processes[0].privateWorkingSetBytes -eq 0 -and
        $null -eq $observations[1].processes[0].privateWorkingSetBytes) 'Missing input and measured zero were conflated'

    $state.Index = 0
    $state.Calls = 0
    $state.Prefix = ''
    $state.TestRetry = $true
    $state.Output = $dense
    & $sampler @params -Output $dense -JsonLines -Dense
    $rows = @(Get-Content -LiteralPath $dense | ConvertFrom-Json)
    Assert-Sampler ($rows.Count -eq 4 -and $state.Calls -eq 2) 'Retry skipped or taken more than once'
    Assert-Sampler ($rows[1].gpu.Count -eq 0 -and $rows[1].gpuError -and
        $rows[1].gpuRetry.firstError -ceq $rows[1].gpuError) 'Unrecovered reading should remain missing'
    Assert-Sampler (!$rows[2].gpuError -and $rows[2].gpuRetry.firstError -ceq 'transient PDH error' -and
        $rows[2].gpuRetry.beganSeconds -le $rows[2].gpuRetry.retrySeconds -and
        $rows[2].gpu.Count -eq 1 -and $rows[2].gpu[0].value -eq 3.25 -and
        !$rows[3].gpuRetry) 'Only a new measurement on the selected process is admissible'

    $state.TestRetry = $false
    $state.Index = 0
    $state.Collision = $true
    $state.Output = $collision
    $failed = $false
    try { & $sampler @params -Output $collision -JsonLines } catch { $failed = $true }
    Assert-Sampler ($failed -and ([IO.File]::ReadAllText($collision) -ceq 'untouched')) 'Output created during collection was overwritten'

    $state.Collision = $false
    $state.MissingRoot = $true
    & $sampler @params -Output $noRoot -JsonLines
    Assert-Sampler (!(Test-Path -LiteralPath $noRoot)) 'A run without an admitted row created misleading evidence'
} finally {
    foreach ($file in @($json,$jsonl,$collision,$noRoot,$phase,$dense)) {
        if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
    }
    Remove-Item -LiteralPath $testRoot
}
Write-Output 'Sampler legacy JSON and opt-in JSONL passed with fixture providers only.'
