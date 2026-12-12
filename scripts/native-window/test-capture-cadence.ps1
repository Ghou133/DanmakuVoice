#requires -Version 7
# Pixel comparisons are deliberately separate from all performance samples.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [Parameter(Mandatory)][string]$Probe,[ValidateSet('tray','min','beside')][string]$State='tray',
      [ValidateRange(6,70)][int]$Count=12)
$ErrorActionPreference='Stop'
$testFolder=$PSScriptRoot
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
        }
        Assert-CaptureLane
        $timeline=@(for($i=0;$i -lt $Count;$i++){,@((800+840*$i),1,740)})
        $before=Send-ResidentCommand @{timeline=$timeline;reset=$true}
        $span=1800+840*$Count
        & $Probe $p.Id $overlay.ToInt64() "$run\cadence" $span --cadence
        if($LASTEXITCODE){throw "WGC timing failed $LASTEXITCODE"}
        $after=Send-ResidentCommand @{dump=$true}
        Assert-CaptureLane
        Assert-ResidentCounts $before $after $Count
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
