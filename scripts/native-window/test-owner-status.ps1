#requires -Version 7.0
# A simulated BiliBili owner and receiver on loopback. No live account,
# network destination, streaming operation or interaction with OBS.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$folder=$PSScriptRoot
& "$folder\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode Bench -Visible -Width 780 -Height 580 -Test {
    . "$folder\resident.ps1"
    . "$folder\resident-sampling.ps1"
    . "$folder\foreground-peer.ps1"
    $peer=[LakePeer]::new()
    try{
        $init=Send-ResidentCommand @{owner_live=$true;owner_report=$true}
        if($init.owner.areas -or $init.owner.since -lt 1){throw 'Unexpected synthetic owner'}
        Connect-ResidentRoom
        Save-LakePage clock 820
        $first=Send-ResidentCommand @{owner_report=$true}
        # Chat independently checks the sender's room. The area list belongs
        # exclusively to the first broadcast request.
        if($first.owner.areas -ne 1 -or $first.owner.reads -lt 1){throw 'No first room observation'}
        Write-LakeTrace 'first' $first.owner
        $clock=[Diagnostics.Stopwatch]::StartNew()
        $prior=Send-ResidentCommand @{reset=$true;timeline=@(@(150,1,320),@(710,2,180))}
        Start-Sleep -Milliseconds 2100
        $after=Send-ResidentCommand @{dump=$true}
        Assert-ResidentCounts $prior $after 3
        Save-LakePage reception
        Invoke-LakeClick '设置'
        Invoke-LakeClick '直播间'
        Invoke-LakeClick '开播台'
        Save-LakePage onair 740
        [void](Find-LakeNode '下播' Button)
        Invoke-LakeClick '关闭开播台'
        Invoke-LakeClick '关闭设置' -Delay 710
        do{
            if(!(Get-LakeState).foreground){throw 'Unexpected foreground change'}
            Start-Sleep -Milliseconds 500
            $active=Send-ResidentCommand @{owner_report=$true}
        }while($active.owner.reads -eq $first.owner.reads -and $clock.Elapsed.TotalSeconds -lt 68)
        $elapsed=$clock.Elapsed.TotalSeconds
        Write-LakeTrace 'foreground-check' @{owner=$active.owner;elapsed=$elapsed}
        if($elapsed -lt 54 -or $active.owner.reads -ne $first.owner.reads+1 -or $active.owner.areas -ne 1){
            throw 'Expected a single periodic owner read without fetching categories again'
        }
        Save-LakePage tick 580
        Show-ResidentPeer $false
        $paused=Send-ResidentCommand @{owner_live=$false;owner_report=$true}
        $clock.Restart()
        do{
            if([LakeWin]::GetForegroundWindow() -ne $peer.Handle){throw 'Project peer lost foreground'}
            Start-Sleep -Milliseconds 1000
        }while($clock.Elapsed.TotalSeconds -lt 62)
        $still=Send-ResidentCommand @{owner_report=$true}
        Write-LakeTrace 'inactive-check' @{owner=$still.owner;elapsed=$clock.Elapsed.TotalSeconds}
        if($still.owner.reads -ne $paused.owner.reads){throw 'Polled the inactive main window'}
        Hide-ResidentPeer
        Set-LakeFront
        Save-LakePage returned 1100
        $last=Send-ResidentCommand @{owner_report=$true}
        Write-LakeTrace 'return-check' $last.owner
        if($last.owner.reads -ne $paused.owner.reads+1 -or $last.owner.areas -ne 1){throw 'Missing refresh on return'}
        Invoke-LakeClick '设置'
        Invoke-LakeClick '直播间'
        Invoke-LakeClick '开播台'
        Save-LakePage ended 740
        $c=[LakeWin]::Client($h)
        Send-LakeWheel -1600 ([int](0.82*$c.w)) ([int](0.69*$c.h)) 620
        Save-LakePage summary
        if(!(Get-LakeEntries|Where-Object name -like '上一场*')){throw 'Missing last session'}
        [void](Find-LakeNode '3 句弹幕 · 3 位朋友说过话' Text)
    }finally{$peer.Dispose()}
}
