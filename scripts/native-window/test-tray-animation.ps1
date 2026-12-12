#requires -Version 7.0
# Direct, fresh portable profiles. Click through the real preview and alternate
# WM_COMMANDs against the project's own Explorer tray recipient during drawing.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
& "$PSScriptRoot\window.ps1" -Mode Direct -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test {
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    Invoke-LakeClick 'OBS 叠加层'
    Invoke-LakeClick '打开透明窗' -Delay 750
    Invoke-LakeClick '调整画面'
    Invoke-LakeClick '高级'
    $r=[LakeWin]::Client($h)
    foreach($delta in -1800,-2400,-1800){
        Send-LakeWheel $delta ([int](0.83*$r.w)) ([int](0.68*$r.h))
    }
    $overlay=Get-LakeWindow 'DanmakuVoice · Overlay'
    foreach($i in 1..12){
        if(($i%3) -eq 1){Invoke-LakeClick '预览弹幕' -Delay 70}
        if($i%2 -eq 0){
            [void][LakeWin]::ShowWindow($h,6)
            Start-Sleep -Milliseconds 350
            if(!(Get-LakeState).iconic){throw 'Minimize failed'}
            [void][LakeWin]::ShowWindow($h,9)
            Start-Sleep -Milliseconds (157+$i)
        }
        Send-LakeTray 3
        $hidden=Get-LakeState
        $active=Get-LakeState $overlay
        if($hidden.visible -or !$active.visible -or $active.foreground -or $active.iconic){
            throw "Tray hide or capture failed during animation $i"
        }
        Send-LakeTray 1
        $shown=Get-LakeState
        if(!$shown.visible -or $shown.iconic -or (Get-LakeState $overlay).foreground){
            throw "Tray restore or capture failed during animation $i"
        }
        Write-LakeTrace 'cycled' @{pass=$i;hidden=$hidden;shown=$shown;output=$active}
        Set-LakeFront
    }
    Invoke-LakeClick '关闭透明窗'
    if((Get-LakeWindow 'DanmakuVoice · Overlay') -ne 0){throw 'Capture window still open'}
}
