# Sample GPU engines on Windows for a pre-existing, isolated test app's process tree.
# No window automation, app launch, command-line inspection or system-setting changes.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateRange(1,2147483647)][int]$RootProcessId,
    [ValidateRange(2,600)][int]$Seconds = 20,
    [Parameter(Mandatory)][Alias('Output')][string]$OutputJson
)
$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne 'Win32NT' -or [IntPtr]::Size -ne 8) { throw 'Windows x64 PowerShell required.' }
$out = [IO.Path]::GetFullPath($OutputJson)
if ([IO.File]::Exists($out)) { throw 'Choose a new GPU evidence file.' }
. (Join-Path $PSScriptRoot 'native-process-tree.ps1')
if (-not ('DanmakuNativeGpuPdh' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public sealed class DanmakuNativeGpuPdh : IDisposable {
    private IntPtr query, counter;
    public sealed class Sample {
        public string Name;
        public uint Status;
        public double Value;
    }
    [StructLayout(LayoutKind.Sequential)] private struct Value { public uint Status; public double Number; }
    [StructLayout(LayoutKind.Sequential)] private struct Item { public IntPtr Name; public Value Val; }
    [DllImport("pdh.dll", CharSet = CharSet.Unicode, ExactSpelling=true)]
    private static extern uint PdhOpenQueryW(string source, IntPtr user, out IntPtr query);
    [DllImport("pdh.dll", CharSet = CharSet.Unicode, ExactSpelling=true)]
    private static extern uint PdhAddEnglishCounterW(IntPtr query, string path, IntPtr user, out IntPtr counter);
    [DllImport("pdh.dll", ExactSpelling=true)] private static extern uint PdhCollectQueryData(IntPtr query);
    [DllImport("pdh.dll", ExactSpelling=true)] private static extern uint PdhGetFormattedCounterArrayW(IntPtr counter, uint format, ref uint size, out uint count, IntPtr data);
    [DllImport("pdh.dll", ExactSpelling=true)] private static extern uint PdhCloseQuery(IntPtr query);
    private static void Check(string op, uint code) {
        if (code != 0) throw new InvalidOperationException(op + ": PDH 0x" + code.ToString("X8"));
    }
    public DanmakuNativeGpuPdh() {
        Check("open", PdhOpenQueryW(null, IntPtr.Zero, out query));
        try { Check("GPU Engine counter", PdhAddEnglishCounterW(query, @"\GPU Engine(*)\Utilization Percentage", IntPtr.Zero, out counter)); }
        catch { Dispose(); throw; }
    }
    public void Collect() { Check("collect", PdhCollectQueryData(query)); }
    public Sample[] Read() {
        const uint more = 0x800007D2, format = 0x200 | 0x8000; // DOUBLE | NOCAP100
        for (int attempt = 0; attempt < 5; ++attempt) {
            uint size = 0, count;
            uint rc = PdhGetFormattedCounterArrayW(counter, format, ref size, out count, IntPtr.Zero);
            if (rc == 0 && size == 0) return new Sample[0];
            if (rc != more) Check("counter size", rc);
            if (size == 0 || size > 64 * 1024 * 1024) throw new InvalidOperationException("unexpected counter buffer size");
            IntPtr mem = Marshal.AllocHGlobal(checked((int)size));
            try {
                uint allocated = size;
                rc = PdhGetFormattedCounterArrayW(counter, format, ref size, out count, mem);
                if (rc == more) continue; // Engine instance set changed.
                Check("read counter", rc);
                int stride = Marshal.SizeOf(typeof(Item));
                if ((ulong)count * (ulong)stride > allocated) throw new InvalidOperationException("invalid counter rows");
                var samples = new List<Sample>();
                for (int i = 0; i < count; ++i) {
                    var row = (Item)Marshal.PtrToStructure(IntPtr.Add(mem, i * stride), typeof(Item));
                    samples.Add(new Sample { Name = Marshal.PtrToStringUni(row.Name), Status = row.Val.Status, Value = row.Val.Number });
                }
                return samples.ToArray();
            } finally { Marshal.FreeHGlobal(mem); }
        }
        throw new InvalidOperationException("counter instance set did not stabilize");
    }
    public void Dispose() {
        if (query != IntPtr.Zero) { PdhCloseQuery(query); query = IntPtr.Zero; }
    }
}
'@
}
function Get-IdentityTree {
    $all = @(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,CreationDate)
    $identities = @{}
    foreach ($p in @(Select-AuditProcessTree $all $RootProcessId)) {
        if ($null -ne $p.CreationDate) { $identities[[int]$p.ProcessId] = $p.CreationDate.ToUniversalTime().Ticks }
    }
    return $identities
}
$rows = [Collections.Generic.List[object]]::new()
$reason = $null
$expectedRoot = $null
$query = $null
try {
    $previous = Get-IdentityTree
    if (-not $previous.ContainsKey($RootProcessId)) { throw 'Root process is not present.' }
    $expectedRoot = $previous[$RootProcessId]
    $query = [DanmakuNativeGpuPdh]::new()
    $query.Collect()
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        Start-Sleep -Milliseconds 1000
        $query.Collect()
        $samples = $query.Read()
        $tree = Get-IdentityTree
        if (-not $tree.ContainsKey($RootProcessId) -or $tree[$RootProcessId] -ne $expectedRoot) {
            $reason = 'Root exited or PID was reused.'
            break
        }
        $stable = @{}
        foreach ($id in $tree.Keys) {
            if ($previous.ContainsKey($id) -and $previous[$id] -eq $tree[$id]) { $stable[$id] = $tree[$id] }
        }
        $changed = $stable.Count -ne $tree.Count -or $stable.Count -ne $previous.Count
        $engines = @{}
        $invalid = 0
        $matching = 0
        foreach ($sample in $samples) {
            if ($sample.Name -notmatch '^pid_(\d+)_(.+)$') { continue }
            $id = [int]$Matches[1]
            $name = $Matches[2]
            if (-not $stable.ContainsKey($id)) { continue }
            ++$matching
            if ($sample.Status -gt 1 -or [double]::IsNaN($sample.Value) -or [double]::IsInfinity($sample.Value) -or $sample.Value -lt 0 -or
                $name -notmatch '^(luid_0x[0-9a-f]+_0x[0-9a-f]+_phys_\d+_eng_\d+)_engtype_([^#]+)(?:#\d+)?$') { ++$invalid; continue }
            # Shares belonging to different PIDs on one physical engine add.
            # Different engines run concurrently. Their percentages must NOT add.
            $engine = $Matches[1]
            $engines[$engine] = [double]$engines[$engine] + [double]$sample.Value
        }
        $status = if ($changed) {'tree_changed'} elseif ($invalid) {'invalid_counter'} elseif (!$matching) {'no_matching_engine_instance'} else {'ok'}
        $peak = if ($status -eq 'ok') { [double](($engines.Values | Measure-Object -Maximum).Maximum) } else { $null }
        $rows.Add([pscustomobject]@{
            seconds=$clock.Elapsed.TotalSeconds; utc=[DateTime]::UtcNow.ToString('o'); status=$status
            stableProcesses=$stable.Count; matchedInstances=$matching; invalidInstances=$invalid
            busiestEnginePercent=$peak; partialEnginePercentByHardware=$engines
        })
        $previous = $tree
    } while ($clock.Elapsed.TotalSeconds -lt $Seconds)
} catch {
    # Unsupported driver/provider, locale or privilege is missing evidence, not idle GPU.
    $reason = $_.Exception.GetBaseException().Message
} finally {
    if ($null -ne $query) { $query.Dispose() }
}
$ok = @($rows | Where-Object { $_.status -eq 'ok' })
$summary = [pscustomobject]@{
    schema=1; source='PDH English GPU Engine / Utilization Percentage; 2 snapshots per rate; observed stable tree'
    rootPid=$RootProcessId; rootCreatedUtcTicks=$expectedRoot; requestedSeconds=$Seconds
    note='Busiest hardware engine across observed descendants, not sum across engines. PIDs born/exited between polls cannot be observed. No matching instances or driver failures are unknown, not zero.'
    status=$(if ($reason -or $ok.Count -ne $rows.Count) { if ($ok.Count) {'partial'} else {'unavailable'} } else {'ok'})
    failure=$reason; validSamples=$ok.Count; samples=@($rows.ToArray())
}
# Atomic create-new prevents concurrent jobs from overwriting results.
$stream = [IO.File]::Open($out, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::Read)
try {
    $bytes = [Text.UTF8Encoding]::new($false).GetBytes(($summary | ConvertTo-Json -Depth 7))
    $stream.Write($bytes, 0, $bytes.Length)
} finally { $stream.Dispose() }
$summary
