#requires -Version 7.0
# Controlled foreground load, never attached to another process. Do not run
# during other measurements, captures or builds. Release QA fixtures only.
[CmdletBinding(DefaultParameterSetName='Alone')]
param(
    [Parameter(Mandatory)][string]$Renderer,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [Parameter(Mandatory,ParameterSetName='App')][string]$Exe,
    [Parameter(Mandatory,ParameterSetName='Alone')][switch]$Alone,
    [ValidateRange(5,180)][int]$Seconds=72,
    [ValidateRange(2,30)][int]$Warmup=8,
    [ValidateRange(1,192)][int]$Waves=56,
    [Parameter(ParameterSetName='App')][switch]$NoOverlay
)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use a new output directory'}
$testFolder=$PSScriptRoot
$Renderer=(Resolve-Path -LiteralPath $Renderer).Path
if(!('DanmakuRenderPeer' -as [type])){
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class DanmakuRenderPeer {
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    public static bool IsFront(IntPtr h, int pid,bool activate){
        if(GetWindowThreadProcessId(h,out var owner)==0 || owner!=pid) return false;
        if(activate && h!=GetForegroundWindow()) SetForegroundWindow(h);
        return h==GetForegroundWindow();
    }
}
"@
}
$test={
    if(!$Alone){
        . "$testFolder\resident.ps1"
        $residentAccessibleSetup=$true
        . "$testFolder\resident-sampling.ps1"
        Connect-ResidentRoom
        if(!$NoOverlay){Set-ResidentOverlay $true}
        Send-LakeTray 3
        Start-Sleep -Milliseconds 520
        if((Get-LakeState).visible){throw 'Tray not hidden'}
        $timeline=Get-ResidentTimeline stream (($Seconds+$Warmup)*1000)
        [IO.File]::WriteAllText("$run\events.json",(ConvertTo-Json -InputObject $timeline -Compress -Depth 4))
    }
    $info=[Diagnostics.ProcessStartInfo]::new($Renderer)
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.WorkingDirectory=$run
    $info.Environment['TEMP']=$info.Environment['TMP']=(New-Item -ItemType Directory -Path "$run\peer-temp").FullName
    foreach($arg in "$run\peer",$Seconds,$Warmup,$Waves){$info.ArgumentList.Add([string]$arg)}
    $load=[Diagnostics.Process]::Start($info)
    try{
        $timeout=[Diagnostics.Stopwatch]::StartNew()
        do{
            if($load.HasExited -or $timeout.Elapsed.TotalSeconds -gt 16){throw "Renderer not ready, see $run\peer"}
            Start-Sleep -Milliseconds 60
        }until([IO.File]::Exists("$run\peer\ready.txt"))
        $owner,$id=(Get-Content "$run\peer\ready.txt" -Raw) -split ' '
        $front=[IntPtr]([long]$id)
        if([int]$owner -ne $load.Id -or !$front){throw 'Peer process mismatch'}
        foreach($i in 1..10){
            if([DanmakuRenderPeer]::IsFront($front,$load.Id,$true)){break}
            Start-Sleep -Milliseconds 100
        }
        if(![DanmakuRenderPeer]::IsFront($front,$load.Id,$false)){throw 'Renderer did not acquire focus'}
        $proof=[ordered]@{peer=(Get-FileHash -LiteralPath $Renderer).Hash;pid=$load.Id;hwnd=$id;alone=[bool]$Alone;seconds=$Seconds;warmup=$Warmup;waves=$Waves}
        if(!$Alone){
            $proof['overlay']=!$NoOverlay
            $proof['events']=(Get-FileHash -LiteralPath "$run\events.json").Hash
            $before=Send-ResidentCommand @{reset=$true;timeline=$timeline}
            $proof['before']=$before.id
        }
        $proof['goUtcMicros']=[long](([datetime]::UtcNow.Ticks-621355968000000000)/10)
        [IO.File]::WriteAllText("$run\peer\go",'start')
        $states=[Collections.Generic.List[object]]::new()
        $deadline=[Diagnostics.Stopwatch]::StartNew()
        while(!$load.WaitForExit(500)){
            if($deadline.Elapsed.TotalSeconds -gt $Seconds+$Warmup+14){throw 'Render loop timed out'}
            if(!$Alone){$states.Add((Get-ResidentState))}
        }
        if($load.ExitCode -ne 0){throw "Renderer exited $($load.ExitCode), see $run\peer"}
        if(!$Alone){
            $after=Send-ResidentCommand @{dump=$true}
            $proof['after']=$after.id
            $proof['expected']=$timeline.Count
            $proof['pcm']=$after.samples.pcm.Count
            $proof['root']=$after.samples.root.Count
            $proof['child']=$after.samples.child.Count
            $states | ConvertTo-Json -Depth 6 -Compress | Set-Content "$run\states.json"
            if($states|Where-Object{$_.main.visible -or $_.main.foreground -or [bool]$_.overlay -eq [bool]$NoOverlay -or $_.overlay.foreground}){
                throw 'App or output left its assigned state'
            }
            Assert-ResidentCounts $before $after $timeline.Count
        }
        $proof|ConvertTo-Json -Depth 6|Set-Content "$run\results.json"
        if(!$Alone){
            Send-LakeTray 1
            Set-LakeFront
            if(!$NoOverlay){Set-ResidentOverlay $false}
        }
    }finally{
        if(!$load.HasExited){$load.Kill(); $load.WaitForExit()}
        $load.Dispose()
    }
}
if($Alone){
    $run=(New-Item -ItemType Directory -Path "$OutputDirectory\run-alone").FullName
    & $test
    Write-Output $run
}else{
    & "$testFolder\window.ps1" -Mode Bench -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test $test
}
