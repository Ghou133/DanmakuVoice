# Requires resident.ps1. One continuous sampler per private test process.
function Set-ResidentPhase([string]$Name){
    [IO.File]::WriteAllText("$run\phase",$Name)
}
function Start-ResidentSampler([int]$Seconds){
    Set-ResidentPhase 'between'
    $info=[Diagnostics.ProcessStartInfo]::new((Get-Command pwsh.exe).Source)
    $info.UseShellExecute=$false
    $info.CreateNoWindow=$true
    $info.WindowStyle='Hidden'
    $info.RedirectStandardOutput=$info.RedirectStandardError=$true
    foreach ($arg in '-NoProfile','-File',"$PSScriptRoot\..\sample-native-performance.ps1",'-RootProcessId',$p.Id,'-PhaseFile',"$run\phase",'-Output',"$run\processes.jsonl",'-Seconds',$Seconds,'-JsonLines','-Dense','-StopFile',"$run\done"){
        $info.ArgumentList.Add([string]$arg)
    }
    $proc=[Diagnostics.Process]::Start($info)
    return @{p=$proc;stdout=$proc.StandardOutput.ReadToEndAsync();stderr=$proc.StandardError.ReadToEndAsync()}
}

function Stop-ResidentSampler {
    [IO.File]::WriteAllText("$run\done",'finished')
    if(!$sampler.p.WaitForExit(26000)){throw 'Sampler did not stop'}
    $sampler.stderr.Result | Set-Content "$run\sampler.err"
    if($sampler.p.ExitCode -ne 0 -or !(Test-Path -LiteralPath "$run\processes.jsonl")){throw 'No sampler result'}
    $sampler.p.Dispose()
}

function Get-ResidentTimeline([string]$Kind,[int]$DurationMs){
    $list=[Collections.Generic.List[object]]::new()
    if($Kind -eq 'stream'){
        for($at=150;$at -lt $DurationMs-900;$at+=840){$list.Add(@($at,1,740))}
    }elseif($Kind -eq 'burst'){
        for($at=150;$at -lt $DurationMs-1550;$at+=2100){$list.Add(@($at,12,100))}
    }
    return ,$list.ToArray()
}

function Assert-ResidentCounts($Before,$After,[int]$Expected){
    if($After.live.history.session_id -ne $Before.live.history.session_id -or !$After.live.running -or
       $After.live.history.messages-$Before.live.history.messages -ne $Expected -or
       $After.live.received-$Before.live.received -ne $Expected -or
       $After.live.enqueued-$Before.live.enqueued -ne $Expected -or $After.old_open -or
       $After.live.errors -or $After.live.no_voice -or $After.live.filtered -or
       $After.playing -or $After.pending -or $After.busy -or $After.samples.faults -or $After.samples.cancelled -or
       $After.samples.input.Count -ne $Expected -or $After.samples.pcm.Count -ne $Expected){throw "Count or drain mismatch, expected $Expected. See $($After.id).json"}
    for($k=0;$k -lt $Expected;$k++){
        if($After.samples.pcm[$k][0] -ne $After.samples.input[$k][0] -or $After.samples.pcm[$k][4] -le 0){throw "PCM sequence mismatch at $k"}
    }
}

function Get-ResidentState {
    $overlay=Get-LakeWindow 'DanmakuVoice · Overlay'
    $main=Get-LakeState
    $front=[LakeWin]::GetForegroundWindow()
    $peerInFront=$null -ne $peer -and $front -eq $peer.Handle
    $placement=if($peerInFront){
        if([LakeWin]::Owner($front) -ne $PID){throw 'Peer process changed'}
        $b=[LakeWin]::Client($front)
        $x,$y,$w,$heightPx=$main.client
        [ordered]@{
            bounds=@($b.x,$b.y,$b.w,$b.h)
            covered=($b.x -le $x -and $b.y -le $y -and ($b.x+$b.w) -ge ($x+$w) -and ($b.y+$b.h) -ge ($y+$heightPx))
            beside=($b.x -ge ($x+$w))
        }
    }
    $display=if($overlay -ne 0){Get-LakeState $overlay}
    return [ordered]@{ms=$watch.ElapsedMilliseconds;utc=[datetime]::UtcNow.ToString('o');main=$main;peer=$peerInFront;placement=$placement;overlay=$display}
}

function Get-ResidentUtcUs { [long](([datetime]::UtcNow.Ticks-621355968000000000)/10) }

function Restore-ResidentLake([string]$Name,[string]$State,[int]$ExpectedHistory=-1){
    if($State -notin 'min','tray','covered','beside'){return}
    $before=Send-ResidentCommand @{reset=$true}
    $utc=Get-ResidentUtcUs
    switch($State){
        'min' {[void][LakeWin]::ShowWindow($h,9)}
        'tray' {Send-LakeTray 1}
        default {Hide-ResidentPeer}
    }
    Set-LakeFront
    Start-Sleep -Milliseconds 740
    $after=Send-ResidentCommand @{dump=$true}
    $frame=$after.samples.root | Where-Object {$_[0] -ge $before.now_us+$utc-$before.utc_us} | Select-Object -First 1
    $elapsed=if($frame){[math]::Round(($frame[1]-$before.now_us-$utc+$before.utc_us)/1000.0,3)}
    Write-LakeTrace 'restore' @{name=$Name;before=$before.id;after=$after.id;utc=$utc;firstDrawMs=$elapsed;main=(Get-LakeState)}
    if($ExpectedHistory -ge 0 -and (!$frame -or $after.samples.projected_messages -ne $ExpectedHistory -or !(Get-LakeState).foreground)){
        throw "Missing restored frame, history or focus for $Name"
    }
}

function Measure-ResidentPhase([string]$State,[string]$Kind,[bool]$Overlay,[int]$Seconds,[int]$Warmup=7){
    $suffix=if($Overlay){'on'}else{'off'}
    $name="$State-$Kind-$suffix"
    $timeline=Get-ResidentTimeline $Kind ($Seconds*1000)
    $expected=0
    foreach($event in $timeline){$expected+=$event[1]}
    $timelineFile="$run\$name-input.json"
    [IO.File]::WriteAllText($timelineFile,(ConvertTo-Json -InputObject $timeline -Compress -Depth 4))
    $hash=(Get-FileHash -LiteralPath $timelineFile).Hash
    switch($State){
        'editor' {Invoke-LakeClick '设置';Invoke-LakeClick '播报规则';Invoke-LakeClick '播报哪些消息';Invoke-LakeClick '礼物最低金额（元）' Edit}
        'min' {[void][LakeWin]::ShowWindow($h,6)}
        'tray' {Send-LakeTray 3}
        'beside' {Show-ResidentPeer $false}
        'covered' {Show-ResidentPeer $true}
        'lake' {Set-LakeFront}
        default {throw "Unknown condition $State"}
    }
    # Warm the render path with the same source. Allow a quiet drain before reset.
    if($Kind -ne 'idle'){
        $warm=Get-ResidentTimeline $Kind ($Warmup*1000)
        [void](Send-ResidentCommand @{timeline=$warm})
    }
    Start-Sleep -Seconds $Warmup
    if($sampler.p.HasExited){throw 'Sampler exited too early'}
    $s=Get-ResidentState
    if(($s.main.iconic -ne ($State -eq 'min')) -or ($s.main.visible -eq ($State -eq 'tray')) -or
       ($s.peer -ne ($State -in 'beside','covered')) -or ($s.main.foreground -ne ($State -in 'editor','lake')) -or
       ($null -ne $s.overlay) -ne $Overlay -or $s.overlay.foreground){throw "Initial window state incorrect for $name. $($s|ConvertTo-Json -Depth 4 -Compress)"}
    Write-LakeTrace 'begin' @{name=$name;expected=$expected;sha256=$hash;state=$s}
    $states=[Collections.Generic.List[object]]::new()
    $states.Add($s)
    $p.Refresh()
    $cpu=$p.TotalProcessorTime.TotalSeconds
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $before=Send-ResidentCommand @{reset=$true;timeline=$timeline}
    if($before.busy -or $before.pending -or $before.playing -or $before.live.overlay -ne $Overlay){throw "Warmup not drained $name"}
    Set-ResidentPhase $name
    $nextEdit=500
    $edit=0
    while($clock.Elapsed.TotalSeconds -lt $Seconds){
        if($State -eq 'editor' -and $clock.ElapsedMilliseconds -ge $nextEdit){
            if($edit -gt 0){Send-LakeKey 35 10; Send-LakeKey 8 10}
            Send-LakeKey (49+$edit%8) 10
            $nextEdit+=2400
            $edit++
        }
        $remain=$Seconds*1000-$clock.ElapsedMilliseconds
        if($remain -le 0){break}
        Start-Sleep -Milliseconds ([math]::Min(450,$remain))
        $states.Add((Get-ResidentState))
    }
    Set-ResidentPhase 'between'
    $p.Refresh()
    $cpuDiff=$p.TotalProcessorTime.TotalSeconds-$cpu
    $elapsed=$clock.Elapsed.TotalSeconds
    $after=Send-ResidentCommand @{dump=$true}
    $states | ConvertTo-Json -Depth 6 -Compress | Set-Content "$run\$name-states.json"
    $summary=[ordered]@{name=$name;before=$before.id;after=$after.id;seconds=$elapsed;rootCpu=100*$cpuDiff/$elapsed;expected=$expected;feed=($after.live.feed_wakes-$before.live.feed_wakes);logic=$after.samples.logic;projections=$after.samples.projections;root=$after.samples.root.Count;child=$after.samples.child.Count;pcm=$after.samples.pcm.Count;peak=$after.samples.peak_pending}
    Write-LakeTrace 'phase' $summary
    $summary | ConvertTo-Json -Compress
    Assert-ResidentCounts $before $after $expected
    if($State -eq 'editor'){
        $actual=(Get-LakeEntries | Where-Object name -eq '礼物最低金额（元）').value
        if($actual -ne [string](1+($edit-1)%8)){throw "Edit did not survive $edit changes ($actual)"}
        Invoke-LakeClick '关闭设置'
    }
    Restore-ResidentLake $name $State
}
