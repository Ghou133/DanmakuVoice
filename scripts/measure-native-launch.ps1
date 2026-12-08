# Compare isolated Windows process launches. No production account, profile, or hook.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateScript({Test-Path -LiteralPath $_ -PathType Leaf})][string]$Executable,
    [Parameter(Mandatory)][ValidateSet('legacy','native')][string]$HostKind,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [ValidateRange(1,30)][int]$Runs = 8,
    [ValidateRange(0,300)][int]$IdleSeconds = 20,
    [switch]$SampleGpu
)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$out = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $out) { throw 'Use a new output directory to preserve prior evidence.' }
New-Item -ItemType Directory -Path $out | Out-Null
if (-not ('DanmakuNativeLaunchBench' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class DanmakuNativeLaunchBench {
    private delegate bool EnumProc(IntPtr hwnd, IntPtr args);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc callback, IntPtr args);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hwnd);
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
}
"@
}
function Measure-One([string]$Name, [int]$SampleSeconds, [switch]$Minimized) {
    $case = Join-Path $out $Name
    New-Item -ItemType Directory -Path $case | Out-Null
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $process = $null
    $window = [IntPtr]::Zero
    $result = [ordered]@{ case = $Name; readiness = 'Owned visible top-level HWND, client area >= 640x420 device px; not a first-frame/interaction marker'; forcedExit = $false }
    try {
        $argsList = if ($HostKind -eq 'legacy') {
            @('--data-dir', ('"{0}"' -f (Join-Path $case 'data')), '--disable-network')
        } else { @('--offline-engine') }
        $process = Start-Process -FilePath $exe -ArgumentList $argsList -WorkingDirectory $case -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $case 'stdout.txt') -RedirectStandardError (Join-Path $case 'stderr.txt')
        do {
            $process.Refresh()
            if ($process.HasExited) { throw "Isolated app exited before an owned window. Code: $($process.ExitCode)." }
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
            $result.resources = & (Join-Path $PSScriptRoot 'measure-runtime.ps1') -RootProcessId $process.Id -Seconds $SampleSeconds -Scenario $Name -OutputCsv (Join-Path $case 'resources.csv')
            if ($SampleGpu) {
                # GPU is a separate consecutive sample to keep CPU sample overhead apart.
                $gpuPath = Join-Path $case 'gpu.json'
                & (Join-Path $PSScriptRoot 'measure-native-gpu.ps1') -RootProcessId $process.Id -Seconds ([Math]::Max(3, [Math]::Min(30, $SampleSeconds))) -OutputJson $gpuPath | Out-Null
                if (Test-Path -LiteralPath $gpuPath) {
                    $gpu = Get-Content -LiteralPath $gpuPath -Raw | ConvertFrom-Json
                    $observed = @($gpu.samples | Where-Object { $null -ne $_.busiestEnginePercent } | ForEach-Object { $_.busiestEnginePercent })
                    $result.gpu = [ordered]@{status=$gpu.status; validSamples=$gpu.validSamples; averageBusiestEnginePercent=$(if ($observed.Count) { ($observed | Measure-Object -Average).Average } else { $null })}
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

$rows = @(for ($i=1; $i -le $Runs; $i++) { Measure-One "launch-$i" 0 })
if ($IdleSeconds -ge 2) {
    $rows += Measure-One 'visible-idle' $IdleSeconds
    $rows += Measure-One 'minimized-idle' $IdleSeconds -Minimized
}
$report = [PSCustomObject]@{
    executable = $exe
    sha256 = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
    osVersion = [Environment]::OSVersion.Version.ToString()
    hostKind = $HostKind
    note = 'Fresh profile per run; neither filesystem caches nor GPU state are flushed. Visibility does not establish paint parity or comparable feature load. GPU is sampled consecutively, if requested. A missing PID instance is not reported as zero.'
    runs = $rows
}
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $out 'summary.json') -Encoding UTF8
$report
if (@($rows | Where-Object { $_.error -or $_.forcedExit -or $_.exitCode -ne 0 }).Count) { throw 'One or more isolated samples failed; see preserved result.json files.' }
