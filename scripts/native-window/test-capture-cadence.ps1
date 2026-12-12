#requires -Version 7
# Pixel comparisons are deliberately separate from all performance samples.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [Parameter(Mandatory)][string]$Probe,[ValidateSet('tray','min','beside')][string]$State='tray',
      [ValidateRange(6,70)][int]$Count=12)
$ErrorActionPreference='Stop'
$testFolder=$PSScriptRoot
if(!(Test-Path -LiteralPath $Probe -PathType Leaf)){throw 'Build capture-overlay.exe before measuring'}
function Get-CaptureClock {
    # Shortest of a series of brackets around the UTC read. WGC's
    # SystemRelativeTime and the Windows Stopwatch both refer to QPC.
    $best=$null
    foreach($i in 1..15){
        $lo=[Diagnostics.Stopwatch]::GetTimestamp()
        $ticks=[DateTime]::UtcNow.Ticks-621355968000000000L
        $hi=[Diagnostics.Stopwatch]::GetTimestamp()
        if(!$best -or $hi-$lo -lt $best.hi-$best.lo){
            $best=@{lo=$lo;hi=$hi;utc100ns=$ticks;frequency=[Diagnostics.Stopwatch]::Frequency}
        }
    }
    $best
}
& "$testFolder\window.ps1" -Mode Bench -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test {
    . "$testFolder\resident.ps1"
    . "$testFolder\foreground-peer.ps1"
    . "$testFolder\resident-sampling.ps1"
    Connect-ResidentRoom
    Set-ResidentOverlay $true
    $overlay=Get-LakeWindow 'DanmakuVoice · Overlay'
    $peer=[LakePeer]::new()
    try {
        switch($State) {
            'tray' {Send-LakeTray 3}
            'min' {[void][LakeWin]::ShowWindow($h,6)}
            'beside' {Show-ResidentPeer $false}
        }
        Start-Sleep -Milliseconds 740
        function Assert-CaptureLane {
            $s=Get-ResidentState
            if($s.main.foreground -or $s.overlay.foreground -or !$s.overlay.visible -or $s.overlay.iconic -or
               $s.main.visible -eq ($State -eq 'tray') -or $s.main.iconic -ne ($State -eq 'min') -or
               $s.peer -ne ($State -eq 'beside')){throw "Capture state invalid for $State"}
            Write-LakeTrace 'capture-lane' $s
            $lanes.Add($s)
        }
        $lanes=[Collections.Generic.List[object]]::new()
        $siProbe=[Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $Probe).Path)
        $siProbe.UseShellExecute=$false
        $siProbe.CreateNoWindow=$true
        $siProbe.WindowStyle='Hidden'
        $siProbe.RedirectStandardOutput=$siProbe.RedirectStandardError=$true
        $span=1800+840*$Count
        foreach($arg in $p.Id,$overlay.ToInt64(),"$run\cadence",$span,'--cadence'){
            $siProbe.ArgumentList.Add([string]$arg)
        }
        Write-LakeTrace 'capture-plan' @{probe=(Get-FileHash -LiteralPath $Probe).Hash;pid=$p.Id
            hwnd=$overlay.ToInt64();count=$Count;state=$State;span=$span}
        Assert-CaptureLane
        $timeline=@(for($i=0;$i -lt $Count;$i++){,@((800+840*$i),1,740)})
        [IO.File]::WriteAllText("$run\capture-input.json",(ConvertTo-Json -InputObject $timeline -Depth 5 -Compress))
        $clock=@{start=Get-CaptureClock}
        $before=Send-ResidentCommand @{timeline=$timeline;reset=$true}
        $clock.ready=Get-CaptureClock
        $probeProcess=[Diagnostics.Process]::Start($siProbe)
        $outText=$probeProcess.StandardOutput.ReadToEndAsync()
        $errText=$probeProcess.StandardError.ReadToEndAsync()
        $deadline=[Diagnostics.Stopwatch]::StartNew()
        try{
            while(!$probeProcess.WaitForExit(460)){
                Assert-CaptureLane
                if($deadline.ElapsedMilliseconds -gt $span+7500){throw 'Capture probe timed out'}
            }
            if($probeProcess.ExitCode){throw "WGC timing failed $($probeProcess.ExitCode)"}
        }finally{
            if(!$probeProcess.HasExited){$probeProcess.Kill();$probeProcess.WaitForExit()}
            $outText.Result|Set-Content "$run\probe.out"
            $errText.Result|Set-Content "$run\probe.err"
            $probeProcess.Dispose()
        }
        $clock.finishing=Get-CaptureClock
        $after=Send-ResidentCommand @{dump=$true}
        $clock.end=Get-CaptureClock
        $clock|ConvertTo-Json -Depth 4|Set-Content "$run\clock.json"
        Assert-CaptureLane
        $lanes|ConvertTo-Json -Depth 6 -Compress|Set-Content "$run\capture-states.json"
        Assert-ResidentCounts $before $after $Count $timeline
        $changes=@(Import-Csv "$run\cadence\frames.csv"|Where-Object changed -eq '1')
        if($changes.Count -lt 5*$Count -or @($changes|Where-Object{$_.width -ne '1920' -or $_.height -ne '1080'}).Count){
            throw 'Missing overlay changes or wrong canvas dimensions'
        }
        $deltas=@(for($i=1;$i -lt $changes.Count;$i++){
            ([long]$changes[$i].time100ns - [long]$changes[$i-1].time100ns)/10000
        })
        if(@($deltas|Where-Object{$_ -lt 0}).Count){throw 'WGC timestamps went backwards'}
        $series=@($deltas|Where-Object{$_ -gt 0 -and $_ -lt 50}|Sort-Object)
        $row=[ordered]@{state=$State;before=$before.id;after=$after.id;child=$after.samples.child.Count
            root=$after.samples.root.Count;pcm=$after.samples.pcm.Count;changed=$changes.Count
            active=$series.Count;gap100=@($deltas|Where-Object{$_ -gt 100}).Count
            active50=$series[[int][math]::Ceiling(0.5*$series.Count)-1]
            active95=$series[[int][math]::Ceiling(0.95*$series.Count)-1]
            active99=$series[[int][math]::Ceiling(0.99*$series.Count)-1]}
        $row|ConvertTo-Json|Set-Content "$run\capture.json"
        $row|ConvertTo-Json -Compress
        if($State -eq 'tray'){Send-LakeTray 1}
        if($State -eq 'min'){[void][LakeWin]::ShowWindow($h,9)}
        if($State -eq 'beside'){Hide-ResidentPeer}
        Set-LakeFront
        Set-ResidentOverlay $false
    } finally {$peer.Dispose()}
}
