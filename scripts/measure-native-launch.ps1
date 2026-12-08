# Compare isolated Windows process launches. No production account, profile, or hook.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateScript({Test-Path -LiteralPath $_ -PathType Leaf})][string]$Executable,
    [Parameter(Mandatory)][ValidateSet('legacy','native')][string]$HostKind,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [ValidateRange(1,30)][int]$Runs = 8,
    [ValidateRange(0,300)][int]$IdleSeconds = 20,
    [switch]$SampleGpu,
    [switch]$NativeFixture,
    [ValidateRange(4,120)][int]$FixtureSampleSeconds = 12
)
$ErrorActionPreference = 'Stop'
if ($NativeFixture -and $HostKind -ne 'native') { throw '-NativeFixture requires the native QA executable built with the qa-fixtures feature.' }
$exe = (Resolve-Path -LiteralPath $Executable).Path
$out = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $out) { throw 'Use a new output directory to preserve prior evidence.' }
New-Item -ItemType Directory -Path $out | Out-Null
if (-not ('DanmakuNativeLaunchBench' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
public static class DanmakuNativeLaunchBench {
    private delegate bool EnumProc(IntPtr hwnd, IntPtr args);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc callback, IntPtr args);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    [StructLayout(LayoutKind.Sequential)] private struct Rect { public int L,T,R,B; }
    public static IntPtr VisibleWindowFor(int pid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hwnd, _) => {
            GetWindowThreadProcessId(hwnd, out uint owner);
            if (owner == pid && IsWindowVisible(hwnd) && GetClientRect(hwnd, out Rect rc)
                && rc.R - rc.L >= 640 && rc.B - rc.T >= 420) { found = hwnd; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public sealed class FocusEvidence {
        public int polls, foregroundVisible, backgroundVisible, minimized, hiddenOrGone;
        public double maximumGapMilliseconds;
    }
    // Separate observer samples continuously across each whole CPU/GPU
    // interval. Only inspect the test HWND and compare the foreground handle;
    // never report other applications or bring any window to the foreground.
    public sealed class FocusObserver {
        private readonly ManualResetEvent stop = new ManualResetEvent(false);
        private readonly Stopwatch clock = Stopwatch.StartNew();
        private readonly Thread worker;
        private readonly IntPtr ownWindow;
        private readonly uint expectedProcess;
        private readonly FocusEvidence evidence = new FocusEvidence();
        private double lastMs;
        public FocusObserver(IntPtr ownWindow, int expectedProcess) {
            this.ownWindow = ownWindow;
            this.expectedProcess = (uint)expectedProcess;
            Observe();
            worker = new Thread(() => { while (!stop.WaitOne(50)) Observe(); });
            worker.IsBackground = true;
            worker.Start();
        }
        private void Observe() {
            double now = clock.Elapsed.TotalMilliseconds;
            evidence.maximumGapMilliseconds = Math.Max(evidence.maximumGapMilliseconds, now - lastMs);
            lastMs = now;
            var fg = GetForegroundWindow();
            GetWindowThreadProcessId(ownWindow, out uint pid);
            if (pid != expectedProcess || !IsWindowVisible(ownWindow)) evidence.hiddenOrGone++;
            else if (IsIconic(ownWindow)) evidence.minimized++;
            else if (fg == ownWindow) evidence.foregroundVisible++;
            else evidence.backgroundVisible++;
            evidence.polls++;
        }
        public FocusEvidence Finish() {
            stop.Set();
            worker.Join();
            Observe();
            stop.Dispose();
            return evidence;
        }
    }
}
"@
}
function Get-FocusResult($Observed) {
    $state = if ($Observed.polls -lt 2 -or $Observed.maximumGapMilliseconds -gt 500) { 'insufficient-observation' }
        elseif ($Observed.foregroundVisible -eq $Observed.polls) { 'visible-foreground' }
        elseif ($Observed.backgroundVisible -eq $Observed.polls) { 'visible-background' }
        elseif ($Observed.minimized -eq $Observed.polls) { 'minimized' }
        elseif ($Observed.hiddenOrGone -eq $Observed.polls) { 'hidden-or-gone' }
        else { 'mixed-window-state' }
    [pscustomobject]@{
        status=$state; observations=$Observed.polls; foregroundVisible=$Observed.foregroundVisible
        backgroundVisible=$Observed.backgroundVisible; minimized=$Observed.minimized
        hiddenOrGone=$Observed.hiddenOrGone; maximumGapMilliseconds=$Observed.maximumGapMilliseconds
    }
}
function Measure-One([string]$Name, [int]$SampleSeconds, [switch]$Minimized, [switch]$Fixture) {
    $case = Join-Path $out $Name
    New-Item -ItemType Directory -Path $case | Out-Null
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $process = $null
    $window = [IntPtr]::Zero
    $result = [ordered]@{
        case = $Name
        workload = $(if ($Fixture) { 'synthetic-rendering-fixture' } else { 'fresh-offline-profile-no-chat' })
        requestedWindowState = $(if ($Minimized) { 'minimized' } else { 'visible-observe-focus' })
        readiness = 'Owned visible top-level HWND, client area >= 640x420 device px; not a first-frame/interaction marker'
        forcedExit = $false
    }
    try {
        $argsList = if ($HostKind -eq 'legacy') {
            @('--data-dir', ('"{0}"' -f (Join-Path $case 'data')), '--disable-network')
        } elseif ($Fixture) {
            # The cap is a safety timeout, not the measured interval. Never
            # mix --fixture with the real-controller --offline-engine option.
            @('--fixture', '--fixture-seconds', (40 + 2 * $SampleSeconds).ToString([Globalization.CultureInfo]::InvariantCulture))
        } else { @('--offline-engine') }
        $process = Start-Process -FilePath $exe -ArgumentList $argsList -WorkingDirectory $case -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $case 'stdout.txt') -RedirectStandardError (Join-Path $case 'stderr.txt')
        do {
            $process.Refresh()
            if ($process.HasExited) {
                $hint = if ($Fixture) { ' Verify the native QA build has the qa-fixtures feature.' } else { '' }
                throw "Isolated app exited before an owned window. Code: $($process.ExitCode).$hint"
            }
            $window = [DanmakuNativeLaunchBench]::VisibleWindowFor($process.Id)
            if ($window -ne [IntPtr]::Zero) { break }
            Start-Sleep -Milliseconds 25
        } while ($clock.Elapsed.TotalSeconds -lt 25)
        if ($window -eq [IntPtr]::Zero) { throw 'Timed out waiting for owned visible window.' }
        $result.visibleHwndMilliseconds = $clock.Elapsed.TotalMilliseconds
        if ($Minimized) {
            [void][DanmakuNativeLaunchBench]::ShowWindowAsync($window, 7)
            $until = [DateTime]::UtcNow.AddSeconds(3)
            do {
                if ([DanmakuNativeLaunchBench]::IsIconic($window)) { break }
                Start-Sleep -Milliseconds 50
            } while ([DateTime]::UtcNow -lt $until)
            if (-not [DanmakuNativeLaunchBench]::IsIconic($window)) { throw 'Minimization was not observed.' }
        }
        if ($SampleSeconds -ge 2) {
            Start-Sleep -Seconds 3
            $cpuObservation = [DanmakuNativeLaunchBench+FocusObserver]::new($window, $process.Id)
            try {
                $cpuPath = Join-Path $case 'resources.csv'
                $result.resources = & (Join-Path $PSScriptRoot 'measure-runtime.ps1') -RootProcessId $process.Id -Seconds $SampleSeconds -Scenario $Name -OutputCsv $cpuPath
                $rates = @(Import-Csv -LiteralPath $cpuPath | Where-Object { -not [string]::IsNullOrWhiteSpace($_.CpuOneCorePercent) })
                # The historic sampler's summary can round null to zero even
                # when it has no interval with two samples. Keep explicit nulls.
                if ($rates.Count -eq 0) {
                    $result.resources.AverageCpuOneCorePercent = $null
                    $result.resources.MaximumCpuOneCorePercent = $null
                }
                $result.resources | Add-Member -NotePropertyName CpuValidSamples -NotePropertyValue $rates.Count
                $result.resources | Add-Member -NotePropertyName CpuStatus -NotePropertyValue $(if ($rates.Count) { 'observed' } else { 'unavailable' })
            } finally {
                $result.cpuWindow = Get-FocusResult ($cpuObservation.Finish())
            }
            if ($SampleGpu) {
                # GPU is a separate consecutive sample to keep CPU sample overhead apart.
                $gpuPath = Join-Path $case 'gpu.json'
                $gpuObservation = [DanmakuNativeLaunchBench+FocusObserver]::new($window, $process.Id)
                try {
                    & (Join-Path $PSScriptRoot 'measure-native-gpu.ps1') -RootProcessId $process.Id -Seconds ([Math]::Max(3, [Math]::Min(30, $SampleSeconds))) -OutputJson $gpuPath | Out-Null
                    $gpu = Get-Content -LiteralPath $gpuPath -Raw | ConvertFrom-Json
                    $observed = @($gpu.samples | Where-Object { $null -ne $_.busiestEnginePercent } | ForEach-Object { $_.busiestEnginePercent })
                    $result.gpu = [ordered]@{status=$gpu.status; validSamples=$gpu.validSamples; averageBusiestEnginePercent=$(if ($observed.Count) { ($observed | Measure-Object -Average).Average } else { $null })}
                } finally {
                    $result.gpuWindow = Get-FocusResult ($gpuObservation.Finish())
                }
            }
        }
    } catch {
        $result.error = $_.Exception.Message
    } finally {
        if ($null -ne $process -and -not $process.HasExited) {
            if ($window -ne [IntPtr]::Zero) {
                [void][DanmakuNativeLaunchBench]::PostMessage($window, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
            }
            if (-not $process.WaitForExit(6000)) {
                $result.forcedExit = $true
                $process.Kill()
                [void]$process.WaitForExit(4000)
            }
        }
        if ($null -ne $process -and $process.HasExited) { $result.exitCode = $process.ExitCode }
        [PSCustomObject]$result | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath (Join-Path $case 'result.json') -Encoding UTF8
    }
    return [PSCustomObject]$result
}

$rows = @()
if ($NativeFixture) {
    $rows += Measure-One 'synthetic-visible' $FixtureSampleSeconds -Fixture
    $rows += Measure-One 'synthetic-minimized' $FixtureSampleSeconds -Fixture -Minimized
} else {
    $rows += @(for ($i=1; $i -le $Runs; $i++) { Measure-One "launch-$i" 0 })
    if ($IdleSeconds -ge 2) {
        $rows += Measure-One 'visible-idle' $IdleSeconds
        $rows += Measure-One 'minimized-idle' $IdleSeconds -Minimized
    }
}
$report = [PSCustomObject]@{
    executable = $exe
    sha256 = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
    osVersion = [Environment]::OSVersion.Version.ToString()
    hostKind = $HostKind
    nativeFixture = [bool]$NativeFixture
    note = 'Fresh profile per run; neither filesystem caches nor GPU state are flushed. Visibility does not establish paint parity or comparable feature load. GPU is sampled consecutively, if requested. A missing PID instance is not reported as zero.'
    windowEvidenceNote = 'Window state at 50 ms polls, not guaranteed continuous foreground or exact frame cadence. No focus is forced. Only a synthetic-rendering-fixture interval classified visible-foreground is eligible to describe foreground fixture activity; visible-background or mixed is not. The QA fixture is synthetic rendering only, without controller, account, audio, network or live event ingestion.'
    runs = $rows
}
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $out 'summary.json') -Encoding UTF8
$report
if (@($rows | Where-Object { $_.error -or $_.forcedExit -or $_.exitCode -ne 0 }).Count) { throw 'One or more isolated samples failed; see preserved result.json files.' }
