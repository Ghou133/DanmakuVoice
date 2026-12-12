#requires -Version 7.0
# Compare ordinary executables with no live room, no QA features and no
# online service. Run one isolated process per sample. The starting commit
# has no ordinary default route and its visible overlay is not equivalent.
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [Parameter(Mandatory)][ValidateSet('lake','editor','min','tray','min-overlay','tray-overlay')][string]$Scene,
    [ValidateSet('StartingPoint','Account','Direct')][string]$Entry='Direct',
    [ValidateRange(8,180)][int]$Duration=72,
    [ValidateRange(3,30)][int]$Warmup=7
)
$ErrorActionPreference='Stop'
$testFolder=$PSScriptRoot
$mode=if($Entry -eq 'Direct'){'Direct'}else{'Account'}
$state=$Scene.Split('-')[0]
$on=$Scene.EndsWith('-overlay')
if($Entry -eq 'StartingPoint' -and $on){throw 'The original overlay occupies the desktop. Use the feature-matched comparison.'}
& "$testFolder\window.ps1" -Mode $mode -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test {
    . "$testFolder\image-evidence.ps1"
    . "$testFolder\foreground-peer.ps1"
    . "$testFolder\resident-sampling.ps1"
    $peer=$null
    $sampler=$null
    Write-ResidentPlan 'measure-portable-idle.ps1' @{
        entry=$Entry;scene=$Scene;duration=$Duration;warmup=$Warmup
        imageAudit=(Get-FileHash -LiteralPath "$testFolder\image-evidence.ps1").Hash
    }
    function Assert-IdleEditor {
        $focused=(Find-LakeNode '礼物最低金额（元）' Edit).Current.HasKeyboardFocus
        Write-LakeTrace 'editor-focus' $focused
        if(!$focused){throw 'The amount editor lost keyboard focus'}
    }
    function Assert-IdleState($Snapshot) {
        $m=$Snapshot.main
        $isFront=$state -in 'lake','editor'
        if($m.foreground -ne $isFront -or $Snapshot.peer -eq $isFront -or
           $m.iconic -ne ($state -eq 'min') -or $m.visible -eq ($state -eq 'tray') -or
           ($null -ne $Snapshot.overlay) -ne $on -or
           ($on -and (!$Snapshot.overlay.visible -or $Snapshot.overlay.iconic -or $Snapshot.overlay.foreground))){
            Write-LakeTrace 'interrupted' @{name=$Scene;state=$Snapshot}
            throw "Window state changed during $Scene"
        }
    }

    function Confirm-IdleClient([string]$Name) {
        $view=Get-LakeState
        if(!$view.foreground -or !$view.visible -or $view.iconic){throw "No visible client at $Name"}
        Save-LakeImage $Name
        $file="$run\$Name.png"
        if(!(Test-LakeClientPixels $file)){throw "No distinguishable client pixels at $Name"}
        Write-LakeTrace 'client-check' @{view=$view;name=$Name;hash=(Get-FileHash -LiteralPath $file).Hash}
    }
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开' -Delay 780
    if((Find-LakeNode '选择声音' Button).Current.IsOffscreen){throw 'Expected the lake'}
    if($state -eq 'editor'){
        Invoke-LakeClick '设置' -Delay 740
        Invoke-LakeClick '播报规则' -Delay 640
        if($Entry -ne 'StartingPoint'){Invoke-LakeClick '播报哪些消息' -Delay 550}
        Invoke-LakeClick '礼物最低金额（元）' Edit
        Assert-IdleEditor
    }
    if($on){
        Invoke-LakeClick '设置' -Delay 740
        Invoke-LakeClick 'OBS 叠加层' -Delay 670
        Invoke-LakeClick '打开透明窗' -Delay 800
        Invoke-LakeClick '关闭设置' -Delay 700
        if((Get-LakeWindow 'DanmakuVoice · Overlay') -eq 0){throw 'Missing capture surface'}
    }
    Confirm-IdleClient 'before'
    try {
        if($state -in 'min','tray'){
            $peer=[LakePeer]::new()
            Enter-ResidentBackground $state
        }
        $sampler=Start-ResidentSampler ($Duration+$Warmup+80)
        $at=$watch.ElapsedMilliseconds+30000
        while(!(Test-Path -LiteralPath "$run\processes.jsonl")){
            if($sampler.p.HasExited -or $watch.ElapsedMilliseconds -gt $at){throw 'Sampler did not initialize'}
            Start-Sleep -Milliseconds 100
        }
        Assert-IdleState (Get-ResidentState)
        Write-LakeTrace 'idle-warmup' $Scene
        Start-Sleep -Seconds $Warmup
        $states=[Collections.Generic.List[object]]::new()
        $first=Get-ResidentState
        Assert-IdleState $first
        Write-LakeTrace 'begin' @{name=$Scene;state=$first}
        $states.Add($first)
        $p.Refresh()
        $cpu=$p.TotalProcessorTime.TotalSeconds
        Set-ResidentPhase $Scene
        $clock=[Diagnostics.Stopwatch]::StartNew()
        try {
            while($clock.Elapsed.TotalSeconds -lt $Duration) {
                Start-Sleep -Milliseconds ([int][Math]::Max(1,[Math]::Min(445,1000*$Duration-$clock.ElapsedMilliseconds)))
                if($sampler.p.HasExited){throw 'Sampler exited during idle measurement'}
                $s=Get-ResidentState
                $states.Add($s)
                Assert-IdleState $s
            }
            $p.Refresh()
            $elapsed=$clock.Elapsed.TotalSeconds
            $summary=[ordered]@{
                name=$Scene;seconds=$elapsed
                rootCpu=(100*($p.TotalProcessorTime.TotalSeconds-$cpu)/$elapsed)
            }
        } finally {
            Set-ResidentPhase 'between'
            $states|ConvertTo-Json -Depth 6 -Compress|Set-Content "$run\$Scene-states.json"
        }
        Write-LakeTrace 'measured' $summary
        Write-Output ($summary|ConvertTo-Json -Compress)
        if($state -eq 'editor'){Assert-IdleEditor}
        if($state -eq 'min'){[void][LakeWin]::ShowWindow($h,9)}
        if($state -eq 'tray'){Send-LakeTray 1}
        if($peer){
            Hide-ResidentPeer
            Set-LakeFront
            Start-Sleep -Milliseconds 560
        }
        Confirm-IdleClient 'after'
        if($on){
            Invoke-LakeClick '设置' -Delay 720
            Invoke-LakeClick 'OBS 叠加层' -Delay 660
            Invoke-LakeClick '关闭透明窗' -Delay 760
            if((Get-LakeWindow 'DanmakuVoice · Overlay') -ne 0){throw 'Output still open'}
        }
    } finally {
        try{if($peer){$peer.Dispose()}}finally{if($sampler){Stop-ResidentSampler}}
    }
}
