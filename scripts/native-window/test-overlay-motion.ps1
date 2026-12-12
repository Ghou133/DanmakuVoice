#requires -Version 7.0
# Reproduce both roots competing for WM_PAINT and verify real WGC alpha and
# animation. The only target is this script's freshly launched test process.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [Parameter(Mandatory)][string]$Probe,
    [ValidateSet('Account','Offline','Temporary','Direct')][string]$Mode='Direct'
)
$ErrorActionPreference='Stop'
& "$PSScriptRoot\window.ps1" -Mode $Mode -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test {
    function Get-Turn([string]$Name,[int]$Duration,[int]$MinChanges,[int]$MaxEmpty=1900000) {
        Assert-LakeHandle $overlay
        $state=Get-LakeState $overlay
        if ($state.foreground -or !$state.visible -or $state.iconic -or
            ($state.exstyle -band 0x08000020) -ne 0x08000020) {
            throw "Invalid output state $Name"
        }
        & $Probe $p.Id $overlay.ToInt64() "$run\$Name" $Duration
        if($LASTEXITCODE){throw "WGC $LASTEXITCODE"}
        $frames=@(Import-Csv "$run\$Name\frames.csv")
        $last=$frames[-1]
        Write-LakeTrace "wgc-$Name" @{overlay=$state;root=Get-LakeState;frame=$last}
        if(!$last -or [int]$last.frame -lt $MinChanges -or [int]$last.alpha0 -gt $MaxEmpty) {
            throw "Stale or missing artwork during $Name"
        }
        foreach ($f in $frames) {
            if ($f.width -ne '1920' -or $f.height -ne '1080' -or $f.invalidAlpha -ne '0' -or
                $f.cornerInk -ne '0' -or [int]$f.partial -lt 10000 -or [int]$f.opaque -lt 1000) {
                throw "Invalid alpha or size during $Name"
            }
        }
        $script:turnFrame=$last
    }

    Set-LakeFront
    $skip=Get-LakeNodes | Where-Object {$_.Current.Name -like '进入湖面*'} | Select-Object -First 1
    if($skip){Invoke-LakeClick $skip.Current.Name}
    Invoke-LakeClick '设置'
    Invoke-LakeClick 'OBS 叠加层'
    Invoke-LakeClick '打开透明窗' -Delay 750
    Invoke-LakeClick '隐藏'
    Invoke-LakeClick '调整画面'
    Invoke-LakeClick '高级'
    $r=[LakeWin]::Client($h)
    foreach ($delta in -1800,-2400,-1800) {
        Send-LakeWheel $delta ([int](0.83*$r.w)) ([int](0.68*$r.h))
    }
    Save-LakePage controls 650
    $overlay=Get-LakeWindow 'DanmakuVoice · Overlay'
    Get-Turn empty 650 1
    $empty=[int]$script:turnFrame.alpha0
    $clock=[Diagnostics.Stopwatch]::StartNew()
    Invoke-LakeClick '预览弹幕' -Delay 50
    Get-Turn start 1050 5 ($empty-10000)
    [void][LakeWin]::ShowWindow($h,6)
    Start-Sleep -Milliseconds 360
    if(!(Get-LakeState).iconic){throw 'Main window not minimized'}
    Get-Turn minimized 1350 5 ($empty-10000)
    [void][LakeWin]::ShowWindow($h,9)
    Start-Sleep -Milliseconds 360
    Send-LakeTray 3
    if((Get-LakeState).visible){throw 'Main still open'}
    Get-Turn tray 470 1 ($empty-10000)
    $wait=16200-$clock.ElapsedMilliseconds
    if($wait -gt 0){Start-Sleep -Milliseconds $wait}
    Get-Turn expiry 4000 3
    if([math]::Abs([int]$script:turnFrame.alpha0-$empty) -gt 256) {
        throw 'Article did not return to the waiting state'
    }
    # A second consumer of the same tray window must see the same final
    # state, without any input, focus change or another data wake.
    Get-Turn settled 650 1
    if([math]::Abs([int]$script:turnFrame.alpha0-$empty) -gt 256) {
        throw 'A fresh capture session still sees expired content'
    }
    Send-LakeTray 1
    Set-LakeFront
    # Both the root preview and the output animate continuously here.
    Invoke-LakeClick '预览醒目留言' -Delay 40
    Get-Turn entry 1500 5 ($empty-110000)
    $first=[int]$script:turnFrame.alpha0
    Invoke-LakeClick '预览醒目留言' -Delay 40
    Get-Turn two 2000 8 ($first-7000)
    if(!(Get-LakeState).foreground){throw 'Output stole focus'}
    Invoke-LakeClick '返回设置'
    Save-LakePage thumb
    Invoke-LakeClick '调整画面'
    Save-LakePage full
    Get-Turn full-output 700 2 ($first-7000)
    Invoke-LakeClick '关闭透明窗'
    if((Get-LakeWindow 'DanmakuVoice · Overlay') -ne 0){throw 'Capture window still open'}
}
