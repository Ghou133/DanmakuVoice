#requires -Version 7
# Verify the page actually presented in the window, not only its accessibility tree.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [Parameter(Mandatory)][string]$Probe,[switch]$Narrow)
$ErrorActionPreference='Stop'
$probe=(Get-Item -LiteralPath $Probe).FullName
$verify=Join-Path $PSScriptRoot 'verify-room-presentation.py'
$base=[IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($OutputDirectory))
. "$PSScriptRoot\migration-fixture.ps1"
function Confirm-RoomFrame([string]$step) {
    Assert-LakeKeyboardFocus $step
    [void](Find-LakeNode '扫码登录' Button)
    [void](Find-LakeNode '87654321' Text)
    [void](Find-LakeNode '未连接' Text)
    if((Get-LakeAuth).modules.Count){throw 'Opening the room loaded authorization UI'}
    Save-LakePage $step
    $duration=1200
    Assert-LakeHandle
    & $probe $p.Id $h.ToInt64() "$run\$step" $duration --lake
    if($LASTEXITCODE){throw "Room probe failed at $step"}
    $report=& python -I -B -X utf8 $verify $run $step $duration
    $code=$LASTEXITCODE
    if($report){Write-LakeTrace 'room-presentation' ($report|ConvertFrom-Json)}
    if($code){throw "Unconfirmed room presentation at $step"}
}
$size=if($Narrow){@{Width=780;Height=580}}else{@{Width=1040;Height=740}}
& "$PSScriptRoot\window.ps1" -Mode Direct -Visible -Exe $Exe -OutputDirectory $OutputDirectory @size -Prepare {
    Invoke-SettingsFixture $root 'room-wal'
} -Test {
    Set-LakeFront
    [void](Find-LakeNode '湖畔晚风（合成版）' Button)
    Invoke-LakeClick '设置'
    Save-LakePage home
    Invoke-LakeClick '直播间'
    Confirm-RoomFrame room
    Invoke-LakeClick '最小化'
    if(![LakeWin]::IsIconic($h)){throw 'Room window did not minimize'}
    Write-LakeTrace 'minimized' (Get-LakeState)
    Assert-LakeHandle
    [void][LakeWin]::ShowWindow($h,9)
    Start-Sleep -Milliseconds 420
    Set-LakeFront
    Confirm-RoomFrame restored
    Invoke-LakeClick '换一个'
    [void](Find-LakeNode '直播间号' Edit)
    Send-LakeKey 27 380
    [void](Find-LakeNode '换一个' Button)
    Invoke-LakeClick '返回设置'
    [void](Find-LakeNode '直播间' Button)
    Save-LakePage home_again
    Invoke-LakeClick '直播间'
    Confirm-RoomFrame reentered
    Invoke-LakeClick '关闭设置'
    [void](Find-LakeNode '湖畔晚风（合成版）' Button)
    Save-LakePage lake
}
Invoke-SettingsFixture $OutputDirectory 'room-migrated'
