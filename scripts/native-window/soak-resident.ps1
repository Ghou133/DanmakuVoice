#requires -Version 7.0
# The normal run injects 60,000 messages across six 10k-message rooms, using
# the real controls to open settings and toggle the capture between phases.
# Only the qa-resident build accepts this isolated, in-memory PCM workload.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [switch]$Quick,
    [ValidateRange(1,12)][int]$Cycles=6,
    [ValidateRange(0,8)][int]$ExtraRooms=0
)
$ErrorActionPreference='Stop'
if($ExtraRooms -and ($Quick -or $Cycles -lt 6)){throw 'Extra rooms only apply to full runs of at least six complete rooms'}
$testFolder=$PSScriptRoot
& "$testFolder\window.ps1" -Mode Bench -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test {
    . "$testFolder\resident.ps1"
    . "$testFolder\foreground-peer.ps1"
    $residentAccessibleSetup=$true
    . "$testFolder\resident-sampling.ps1"
    $bursts=if($Quick){4}else{250}
    $loops=if($Quick){2}else{$Cycles}
    $seconds=if($Quick){4}else{151}
    $rest=if($Quick){3}else{12}
    $plan=@{quick=[bool]$Quick;cycles=$loops;bursts=$bursts;duration=$seconds;rest=$rest}
    if($ExtraRooms){$plan.extraRooms=$ExtraRooms}
    Write-ResidentPlan 'soak-resident.ps1' $plan
    $events=[Collections.Generic.List[object]]::new()
    for($i=0;$i -lt $bursts;$i++){
        $events.Add(@((150+600*$i),10,40))
    }
    $timeline=$events.ToArray()
    $expected=10*$bursts
    [IO.File]::WriteAllText("$run\events.json",(ConvertTo-Json -InputObject $timeline -Depth 4 -Compress))
    $sha=(Get-FileHash "$run\events.json").Hash
    $total=0
    $started=[Diagnostics.Stopwatch]::StartNew()
    $sampler=Start-ResidentSampler (180+($loops+$ExtraRooms)*($seconds*4+155))
    function Save-RoomMark([string]$Mark,[int]$Count){
        $phase="$Mark-$Count"
        Set-ResidentPhase $phase
        Start-Sleep -Seconds $rest
        # A second, process-local reading at the end of each rest period.
        Set-ResidentPhase 'between'
        $now=Send-ResidentCommand @{video_report=$true}
        $s=Get-ResidentState
        if(!$s.main.foreground -or $s.overlay -or $now.live.history.messages -ne $Count -or
           $now.pending -or $now.playing -or $now.busy -or $now.old_open -or $now.live.overlay -or
           $now.live.room -ne $room -or !$now.live.running -or $sampler.p.HasExited){
            throw "Unexpected room at $phase. See $($now.id).json"
        }
        Assert-ResidentView $now $now.live.history
        $p.Refresh()
        $result=[ordered]@{phase=$phase;total=$total;messages=$Count;room=$room;id=$now.id;seconds=$started.Elapsed.TotalSeconds;handles=$p.HandleCount;commit=$p.PrivateMemorySize64;threads=$p.Threads.Count;windows=$s}
        Write-LakeTrace 'checkpoint' $result
        Set-ResidentPhase 'between'
    }
    $peer=[LakePeer]::new()
    try{
        Connect-ResidentRoom
        $room=77
        # Exercise creation/destruction before recording the empty-room plateau.
        Set-ResidentOverlay $true
        Set-ResidentOverlay $false
        Save-RoomMark 'start' 0
        $accepted=0
        $rejected=[Collections.Generic.List[int]]::new()
        foreach($cycle in 1..($loops+$ExtraRooms)){
            $interrupted=$false
            $on=$false
            $count=0
            foreach($stage in 'min-off','tray-on','min-on','tray-off'){
                $state,$display=$stage -split '-'
                $name="room$cycle-$stage"
                if(($display -eq 'on') -ne $on){
                    $on=!$on
                    Set-ResidentOverlay $on
                }
                Enter-ResidentBackground $state
                Start-Sleep -Milliseconds 700
                $s=Get-ResidentState
                Write-LakeTrace 'soak-begin' @{name=$name;expected=$expected;sha256=$sha;state=$s}
                $p.Refresh()
                $cpu=$p.TotalProcessorTime.TotalSeconds
                $clock=[Diagnostics.Stopwatch]::StartNew()
                $before=Send-ResidentCommand @{reset=$true;timeline=$timeline}
                Set-ResidentPhase $name
                $states=[Collections.Generic.List[object]]::new()
                $states.Add($s)
                do{
                    Start-Sleep -Milliseconds 500
                    $states.Add((Get-ResidentState))
                }until($clock.Elapsed.TotalSeconds -ge $seconds)
                Set-ResidentPhase 'between'
                $p.Refresh()
                $consumed=$p.TotalProcessorTime.TotalSeconds-$cpu
                $elapsed=$clock.Elapsed.TotalSeconds
                $after=Send-ResidentCommand @{dump=$true;video_report=$true}
                $states | ConvertTo-Json -Depth 6 -Compress | Set-Content "$run\$name-states.json"
                $wrong=@($states|Where-Object {!$_.peer -or $_.main.foreground -or $_.main.iconic -ne ($state -eq 'min') -or
                    $_.main.visible -eq ($state -eq 'tray') -or [bool]$_.overlay -ne $on -or
                    ($on -and (!$_.overlay.visible -or $_.overlay.iconic -or $_.overlay.foreground))}).Count
                $summary=[ordered]@{name=$name;before=$before.id;after=$after.id;seconds=$elapsed;wrong=$wrong;rootCpu=100*$consumed/$elapsed;expected=$expected;feed=($after.live.feed_wakes-$before.live.feed_wakes);logic=$after.samples.logic;projections=$after.samples.projections;root=$after.samples.root.Count;child=$after.samples.child.Count;pcm=$after.samples.pcm.Count;peak=$after.samples.peak_pending}
                Write-LakeTrace 'soak-load' $summary
                $summary | ConvertTo-Json -Compress
                Assert-ResidentCounts $before $after $expected $timeline
                $total+=$expected
                $count+=$expected
                # No focus recovery during the sample. When requested, a foreign
                # foreground transfer costs the entire room. Preserve the original
                # mismatch and continue the same long-lived process for another
                # full 10k room. No application or output errors are eligible.
                $offPeer=@($states|Where-Object {!$_.peer -and $null -eq $_.placement}).Count
                $badApp=@($states|Where-Object {$_.main.foreground -or $_.main.iconic -ne ($state -eq 'min') -or
                    $_.main.visible -eq ($state -eq 'tray') -or [bool]$_.overlay -ne $on -or
                    ($on -and (!$_.overlay.visible -or $_.overlay.iconic -or $_.overlay.foreground))}).Count
                if($wrong -and $ExtraRooms -and $states[0].peer -and $offPeer -eq $wrong -and !$badApp){
                    $interrupted=$true
                    Write-LakeTrace 'soak-peer-loss' @{cycle=$cycle;name=$name;samples=$offPeer}
                }elseif($wrong){throw "State mismatch for $name"}
                if($after.live.history.messages -ne $count -or $after.live.overlay -ne $on -or ($on -and !$summary.child)){
                    throw "State mismatch for $name"
                }
                Restore-ResidentLake $name $state -History $after.live.history
            }
            Save-RoomMark "full$cycle" $count
            $room=155-$room
            Switch-ResidentRoom $room
            Save-RoomMark "clean$cycle" 0
            if($interrupted){$rejected.Add($cycle)}else{$accepted++}
            if($ExtraRooms){
                Write-LakeTrace 'soak-room' @{cycle=$cycle;rejected=$interrupted;accepted=$accepted}
            }
            if($accepted -eq $loops){break}
        }
        if($accepted -ne $loops){throw 'Not enough uninterrupted rooms'}
        if(!$Quick -and $Cycles -ge 6 -and ($started.Elapsed.TotalSeconds -lt 3600 -or $total -ne 10000*($Cycles+$rejected.Count))){
            throw 'Short workload'
        }
        Write-LakeTrace 'soak-complete' @{seconds=$started.Elapsed.TotalSeconds;messages=$total;quick=[bool]$Quick}
    }finally{try{$peer.Dispose()}finally{Stop-ResidentSampler}}
}
