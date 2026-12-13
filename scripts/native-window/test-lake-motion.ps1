#requires -Version 7
# WGC motion / blink verification. No screen DC and no pointer motion. This is
# a visual acceptance run. Run timings and resource counters separately.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [Parameter(Mandatory)][string]$Probe,[switch]$Bench,[switch]$Narrow,
      [switch]$Beside,[switch]$Obs,[switch]$FramesOnly)
$ErrorActionPreference='Stop'
$probe=(Resolve-Path -LiteralPath $Probe).Path
$TestFolder=$PSScriptRoot
$route=if($Bench){'Bench'}else{'Direct'}
$dim=if($Narrow){@{Width=780;Height=580}}else{@{}}
& "$TestFolder\window.ps1" -Exe $Exe -Mode $route -OutputDirectory $OutputDirectory -Visible @dim -Test {
    function Watch-Window([string]$tag,[int]$ms,[scriptblock]$action){
        Assert-LakeHandle
        $s=[Diagnostics.ProcessStartInfo]::new($probe)
        $s.UseShellExecute=$false
        $s.CreateNoWindow=$true
        $s.WindowStyle='Hidden'
        $s.RedirectStandardOutput=$true
        $s.RedirectStandardError=$true
        foreach($x in @($p.Id,$h.ToInt64(),"$run\$tag",$ms,'--lake')){$s.ArgumentList.Add($x)}
        $q=[Diagnostics.Process]::Start($s)
        $start=[Diagnostics.Stopwatch]::StartNew()
        try{
            while(!$q.HasExited -and (!(Test-Path "$run\$tag\frames.csv") -or (Get-Item "$run\$tag\frames.csv").Length -lt 112) -and $start.ElapsedMilliseconds -lt 1500){Start-Sleep -Milliseconds 8}
            Write-LakeTrace 'begin' @{tag=$tag;ms=$start.ElapsedMilliseconds;foreground=([LakeWin]::GetForegroundWindow() -eq $h)}
            if(!$q.HasExited -and $action){& $action}
        }finally{
            if(!$q.WaitForExit($ms+3000)){throw 'Probe timeout'}
            if($q.ExitCode -ne 0){throw "Probe exited $($q.ExitCode) $($q.StandardError.ReadToEnd())"}
            $rows=@(Import-Csv "$run\$tag\frames.csv")
            $q.Dispose()
            $front=[int]($tag -notin 'beside','uncover')
            $changes=@($rows|Where-Object changed -eq '1')
            $gaps=@(for($i=1;$i -lt $changes.Count;$i++){
                ([long]$changes[$i].time100ns-[long]$changes[$i-1].time100ns)/10000
            }) | Sort-Object
            if(@($gaps).Count -lt 4){throw "Motion stalled in $tag, $($changes.Count) distinct frames"}
            $blank=@($rows|Where-Object {[int]$_.span -lt 10})
            $text=@($changes|Where-Object {[double]$_.textDelta -gt 0.5})
            $water=@($changes|Where-Object {[double]$_.lakeDelta -gt 0})
            $sheet=@($changes|Where-Object {[double]$_.panelDelta -gt 1})
            $info=@{tag=$tag;frames=$rows.Count;changed=$changes.Count;ms=$rows[-1].ms
                cursorMoves=$rows[-1].drifts;foreground=$rows[-1].front;blank=$blank.Count
                p95=$gaps[[math]::Ceiling($gaps.Length*.95)-1];p99=$gaps[[math]::Ceiling($gaps.Length*.99)-1]
                longest=$gaps[-1];text=$text.Count;water=$water.Count;sheet=$sheet.Count}
            if(Test-Path -LiteralPath "$run\$tag\monitor-hz.txt"){
                $info.monitorHz=[int](Get-Content -LiteralPath "$run\$tag\monitor-hz.txt" -Raw)
            }
            if($Bench){
                $ticks=Send-ResidentCommand @{dump=$true}
                $ticks.samples.root|ConvertTo-Json -Depth 4 -Compress|Set-Content -LiteralPath "$run\$tag\root-ui.json"
                $sampleMs=$ms-250
                $recent=@($ticks.samples.root|Where-Object{$_[0] -gt ($ticks.now_us-$sampleMs*1000)})
                $info.uiPerSecond=[math]::Round($recent.Count*1000/$sampleMs,2)
            }
            Write-LakeTrace 'end' $info
            $info|ConvertTo-Json -Compress
            if($rows[-1].drifts -ne '0' -or @($rows|Where-Object {[int]$_.front -ne $front}).Count){
                throw "Invalid visibility or pointer movement during $tag"
            }
            if($blank.Count){throw "Uniform frame in $tag at $($blank[0].ms) ms"}
            # The compositor can send duplicates or damage-only updates. Check
            # the application's recorded root paint calls, not total WGC frames.
            if($Bench -and $info.uiPerSecond -gt 64){
                throw "Unexpected root redraw rate in $tag ($($info.uiPerSecond)/s)"
            }
            if($changes.Count -lt ($ms/1000*15) -or $gaps[-1] -gt 350 -or
              [int]$changes[-1].ms -lt ($ms-350) -or [int]$changes[0].ms -gt 350 -or $water.Count -lt 5){
                throw "A visible lake stalled in $tag"
            }
            if($Bench -and $tag -in 'caption','beside' -and $text.Count -lt 3){throw "No caption animation in $tag"}
            if($tag -eq 'pages' -and $sheet.Count -lt 10){throw 'Missing page/scroll changes'}
        }
    }
    Set-LakeFront
    if($Bench){
        . "$TestFolder\resident.ps1"
        Connect-ResidentRoom
    }else{
        Invoke-LakeClick '进入湖面，下次直接打开' -Delay 820
    }
    if($Obs){
        Invoke-LakeClick '设置'
        Invoke-LakeClick 'OBS 叠加层'
        Invoke-LakeClick '打开透明窗'
        Invoke-LakeClick '关闭设置'
    }
    $rc=[LakeWin]::Client($h)
    $sc=[LakeWin]::GetDpiForWindow($h)/96
    if(!$FramesOnly){
        Watch-Window surface 2480
        if($Bench){
            Watch-Window caption 3670 {
                $null=Send-ResidentCommand @{timeline=@(,@(245,1,1840))}
            }
            $status=Send-ResidentCommand @{dump=$true;video_report=$true}
            $status|ConvertTo-Json -Depth 14|Set-Content -LiteralPath "$run\caption-state.json"
        }
    }
    if($Beside){
        . "$TestFolder\foreground-peer.ps1"
        $peer=[LakePeer]::new()
        try{
            Show-ResidentPeer $false
            Watch-Window beside 3560 {
                if($Bench){$null=Send-ResidentCommand @{timeline=@(,@(420,1,1840))}}
            }
            if([LakeWin]::GetForegroundWindow() -ne $peer.Handle){throw 'Unexpected test foreground'}
            Hide-ResidentPeer
            Set-LakeFront
            Watch-Window resume 1380
            if($Bench){
                Show-ResidentPeer $true
                Start-Sleep -Milliseconds 300
                $null=Send-ResidentCommand @{reset=$true}
                Start-Sleep -Milliseconds 1450
                $r=Send-ResidentCommand @{dump=$true}
                Write-LakeTrace 'covered' @{ui=$r.samples.root.Count;logic=$r.samples.logic.Count}
                if($r.samples.root.Count -gt 3){throw 'Lake kept painting behind fully opaque peer'}
                $outer=[LakeWin]::Client($h)
                $x=$outer.x+$outer.w+20
                if($x+192 -gt [LakeWin]::GetSystemMetrics(0)){throw "Test peer doesn't fit"}
                if([LakeWin]::Owner($peer.Handle) -ne $PID -or [LakeWin]::GetForegroundWindow() -ne $peer.Handle){throw 'Peer lost foreground'}
                if(![LakeWin]::SetWindowPos($peer.Handle,0,$x,$outer.y,192,108,0x14)){throw 'Move test peer failed'}
                $pos=[LakeWin]::Client($peer.Handle)
                if($pos.x -lt $outer.x+$outer.w){throw 'Peer still covers client'}
                Watch-Window uncover 2130
                if([LakeWin]::GetForegroundWindow() -ne $peer.Handle){throw 'Peer lost foreground after moving'}
                if(![LakeWin]::SetWindowPos($peer.Handle,0,($outer.x-8),($outer.y-8),($outer.w+16),($outer.h+16),0x14)){throw 'Cover again failed'}
                Start-Sleep -Milliseconds 400
                $null=Send-ResidentCommand @{reset=$true}
                Start-Sleep -Milliseconds 1200
                $r=Send-ResidentCommand @{dump=$true}
                if([LakeWin]::GetForegroundWindow() -ne $peer.Handle){throw 'Peer lost foreground on re-cover'}
                Write-LakeTrace 'covered-again' @{ui=$r.samples.root.Count;logic=$r.samples.logic.Count}
                if($r.samples.root.Count -gt 3){throw 'Lake kept painting behind fully opaque peer'}
                Hide-ResidentPeer
                Set-LakeFront
            }
        }finally{$peer.Dispose()}
    }
    if(!$Beside){
        Watch-Window pages 6190 {
            Start-Sleep -Milliseconds 120
            Invoke-LakeClick '设置' -Delay 720
            Invoke-LakeClick '播报规则' -Delay 570
            Invoke-LakeClick '播报哪些消息' -Delay 430
            Invoke-LakeClick '播报模板' -Delay 430
            foreach($delta in @(-240,-240,-240,240,240,240)){Send-LakeWheel $delta ($rc.w-180*$sc) (320*$sc) 220}
            Invoke-LakeClick '返回设置' -Delay 540
            Invoke-LakeClick 'OBS 叠加层' -Delay 520
            Invoke-LakeClick '返回设置' -Delay 440
            Invoke-LakeClick '关闭设置' -Delay 0
        }
        [void](Find-LakeNode $(if($Bench){'映月'}else{'选择声音'}) Button)
        Watch-Window back 1640
    }
}
