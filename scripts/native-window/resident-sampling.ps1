# One continuous sampler per private test process. Injected workloads also load resident.ps1.
# Applications under test start on the primary display. Record its actual
# physical mode independently of client size, DPI and compositor delivery.
if(!('LakeTestDisplayMode' -as [type])){
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class LakeTestDisplayMode {
    // Public DEVMODEW header. A zeroed dmDriverExtra requests no driver data.
    [StructLayout(LayoutKind.Explicit, Size=220)]
    struct Mode {
        [FieldOffset(68)] public ushort Size;
        [FieldOffset(172)] public uint Width;
        [FieldOffset(176)] public uint Height;
        [FieldOffset(184)] public uint Refresh;
    }
    [DllImport("user32.dll", ExactSpelling=true)]
    static extern bool EnumDisplaySettingsW(IntPtr name, int index, ref Mode mode);
    public static uint[] Read() {
        var mode=new Mode {Size=(ushort)Marshal.SizeOf<Mode>()};
        if(!EnumDisplaySettingsW(IntPtr.Zero,-1,ref mode)) return null;
        return new uint[] {mode.Width, mode.Height, mode.Refresh};
    }
}
"@
}

function Write-ResidentPlan([string]$Entry,[hashtable]$Options){
    # Hash the driving code once before the sampler starts. The analyzer also
    # re-hashes the isolated executable, inputs and raw traces after exit.
    $scripts=[ordered]@{}
    foreach($file in $Entry,'resident-sampling.ps1','resident.ps1','window.ps1','foreground-peer.ps1',
            '../sample-native-performance.ps1','../native-process-memory.ps1','../native-process-tree.ps1'){
        $scripts[$file]=(Get-FileHash -LiteralPath (Join-Path $PSScriptRoot $file) -Algorithm SHA256).Hash
    }
    $proof=Get-Content -LiteralPath "$root\lake-test.json" -Raw | ConvertFrom-Json
    Write-LakeTrace 'resident-plan' ([ordered]@{
        schema=1;entry=$Entry;options=$Options;scripts=$scripts;pid=$p.Id
        executable=[IO.Path]::GetFileName($bin);binary=$proof.sha256
    })
}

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
    }elseif($Kind -eq 'sparse'){
        # Example: 100 messages spread over an hour, including quiet gaps.
        for($at=1500;$at -lt $DurationMs-900;$at+=36000){$list.Add(@($at,1,740))}
    }elseif($Kind -eq 'cluster'){
        # One group per trial. Leave even a 3-second warm-up time to drain.
        $list.Add(@(150,6,400))
    }elseif($Kind -ne 'idle'){
        throw "Unknown resident timeline $Kind"
    }
    return ,$list.ToArray()
}

function Assert-ResidentCounts($Before,$After,[int]$Expected,$Timeline=$null){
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
    if($null -ne $Timeline){
        $idx=0
        foreach($group in $Timeline){
            for($n=0;$n -lt $group[1];$n++){
                $event=$After.samples.input[$idx]
                $pcm=$After.samples.pcm[$idx]
                if($event[1] -ne $Before.now_us+1000*$group[0] -or $event[2] -ne $pcm[1] -or
                   $pcm[4] -ne 24*$group[2] -or $pcm[1] -gt $pcm[2] -or $pcm[2] -gt $pcm[3] -or
                   $pcm[3] -gt $After.now_us){throw "Input or PCM timing/size mismatch at $idx"}
                $idx++
            }
        }
        if($idx -ne $Expected){throw "Timeline count mismatch, expected $Expected"}
    }
}

function Get-ResidentState {
    $overlay=Get-LakeWindow 'DanmakuVoice · Overlay'
    $main=Get-LakeState
    $front=[LakeWin]::GetForegroundWindow()
    $peerInFront=$null -ne $peer -and $front -eq $peer.Handle
    $placement=if($peerInFront){
        if([LakeWin]::Owner($front) -ne $PID){throw 'Peer process changed'}
        if(![LakeWin]::IsWindowVisible($front) -or [LakeWin]::IsIconic($front)){throw 'Foreground peer not visible'}
        $b=[LakeWin]::Client($front)
        $x,$y,$w,$heightPx=$main.client
        [ordered]@{
            hwnd=$front.ToInt64()
            bounds=@($b.x,$b.y,$b.w,$b.h)
            covered=($b.x -le $x -and $b.y -le $y -and ($b.x+$b.w) -ge ($x+$w) -and ($b.y+$b.h) -ge ($y+$heightPx))
            beside=($b.x -ge ($x+$w))
        }
    }
    $display=if($overlay -ne 0){Get-LakeState $overlay}
    return [ordered]@{ms=$watch.ElapsedMilliseconds;utc=[datetime]::UtcNow.ToString('o');main=$main;peer=$peerInFront;placement=$placement;overlay=$display;displayMode=[LakeTestDisplayMode]::Read()}
}

function Get-ResidentUtcUs { [long](([datetime]::UtcNow.Ticks-621355968000000000)/10) }

function Assert-ResidentView($Snapshot,$History,[long]$Since=0){
    $view=$Snapshot.ui
    $live=$Snapshot.live.history
    $tail=if($History.messages){$History.messages}else{$null}
    if(!$view -or !$History.session_id -or !$Snapshot.live.running -or
       $view.at_us -lt $Since -or $view.session_id -cne $History.session_id -or
       $view.room_id -ne $History.room_id -or $view.messages -ne $History.messages -or
       $view.last_sequence -ne $tail -or $live.session_id -cne $History.session_id -or
       $live.room_id -ne $History.room_id -or $live.messages -ne $History.messages){
        throw "Root UI did not read the current room, history and last event. See $($Snapshot.id).json"
    }
}

function Enter-ResidentBackground([ValidateSet('min','tray','covered','beside')][string]$State) {
    # Minimize without activation only after our own peer has foreground.
    # SW_MINIMIZE can leave an iconic HWND in front, or activate an unrelated
    # application. Never reclaim focus or retry during measurement.
    Show-ResidentPeer ($State -eq 'covered')
    if($State -eq 'min'){[void][LakeWin]::ShowWindow($h,7)}
    if($State -eq 'tray'){Send-LakeTray 3}
}

function Restore-ResidentLake([string]$Name,[string]$State,[int]$ExpectedHistory=-1,$History=$null){
    if($State -notin 'min','tray','covered','beside'){return}
    $before=Send-ResidentCommand @{reset=$true}
    $utc=Get-ResidentUtcUs
    switch($State){
        'min' {[void][LakeWin]::ShowWindow($h,9)}
        'tray' {Send-LakeTray 1}
    }
    if($null -ne $peer){Hide-ResidentPeer}
    Set-LakeFront
    Start-Sleep -Milliseconds 740
    $after=Send-ResidentCommand @{dump=$true}
    $frame=$after.samples.root | Where-Object {$_[0] -ge $before.now_us+$utc-$before.utc_us} | Select-Object -First 1
    $elapsed=if($frame){[math]::Round(($frame[1]-$before.now_us-$utc+$before.utc_us)/1000.0,3)}
    $main=Get-LakeState
    Write-LakeTrace 'restore' @{name=$Name;before=$before.id;after=$after.id;utc=$utc;firstDrawMs=$elapsed;main=$main}
    if(!$frame -or !$main.foreground -or !$main.visible -or $main.iconic -or
       ($ExpectedHistory -ge 0 -and $after.samples.projected_messages -ne $ExpectedHistory)){
        throw "Missing restored frame, history or focus for $Name"
    }
    if($null -ne $History){
        Assert-ResidentView $after $History ($before.now_us+$utc-$before.utc_us)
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
        'editor' {Invoke-ResidentControl '设置';Invoke-ResidentControl '播报规则';Invoke-ResidentControl '播报哪些消息';Invoke-ResidentControl '礼物最低金额（元）' Edit}
        {$_ -in 'min','tray','beside','covered'} {Enter-ResidentBackground $State}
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
       ($s.peer -ne ($State -in 'min','tray','beside','covered')) -or ($s.main.foreground -ne ($State -in 'editor','lake')) -or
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
        $sample=Get-ResidentState
        $states.Add($sample)
        # A foreground transfer invalidates the complete isolated trial. Do
        # not reclaim focus or silently discard intervals during recording.
        if($abortOnTransfer -and (($sample.main.foreground -ne ($State -in 'editor','lake')) -or
           ($sample.peer -ne ($State -in 'min','tray','beside','covered')))){
            Set-ResidentPhase 'between'
            $states | ConvertTo-Json -Depth 6 -Compress | Set-Content "$run\$name-states.json"
            Write-LakeTrace 'interrupted' @{name=$name;state=$sample}
            throw "Foreground transfer during $name"
        }
    }
    Set-ResidentPhase 'between'
    $p.Refresh()
    $cpuDiff=$p.TotalProcessorTime.TotalSeconds-$cpu
    $elapsed=$clock.Elapsed.TotalSeconds
    $fields=@{dump=$true}
    # New resident builds can query process-local DXGI usage. Keep this
    # outside the measured interval and compatible with earlier probes.
    if($before.can_query_video){$fields.video_report=$true}
    $after=Send-ResidentCommand $fields
    $states | ConvertTo-Json -Depth 6 -Compress | Set-Content "$run\$name-states.json"
    $summary=[ordered]@{name=$name;before=$before.id;after=$after.id;seconds=$elapsed;rootCpu=100*$cpuDiff/$elapsed;expected=$expected;feed=($after.live.feed_wakes-$before.live.feed_wakes);logic=$after.samples.logic;projections=$after.samples.projections;root=$after.samples.root.Count;child=$after.samples.child.Count;pcm=$after.samples.pcm.Count;peak=$after.samples.peak_pending}
    Write-LakeTrace 'phase' $summary
    $summary | ConvertTo-Json -Compress
    Assert-ResidentCounts $before $after $expected $timeline
    if($Overlay -and $expected -and !$summary.child){throw "Missing visible capture draw for $name"}
    if($State -eq 'lake'){Assert-ResidentView $after $after.live.history}
    if($State -eq 'editor'){
        $actual=(Get-LakeEntries | Where-Object name -eq '礼物最低金额（元）').value
        if($actual -ne [string](1+($edit-1)%8)){throw "Edit did not survive $edit changes ($actual)"}
        Invoke-ResidentControl '关闭设置'
    }
    Restore-ResidentLake $name $State -History $after.live.history
}
