#requires -Version 7
# Verify the page actually presented in the window, not only its accessibility tree.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [Parameter(Mandatory)][string]$Probe,[switch]$Narrow,[switch]$QuickLeave)
$ErrorActionPreference='Stop'
$probe=(Get-Item -LiteralPath $Probe).FullName
$verify=Join-Path $PSScriptRoot 'verify-room-presentation.py'
$base=[IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($OutputDirectory))
. "$PSScriptRoot\migration-fixture.ps1"
function Open-RoomControl([string]$Label,[string]$Over) {
    Assert-LakeKeyboardFocus $Label
    if(!$QuickLeave){Invoke-LakeClick $Label;return}
    # Both positions must come from visible buttons in the same window.
    $r=[LakeWin]::Client($h)
    $hits=@(foreach($key in $Label,$Over){
        $elem=Find-LakeNode $key Button
        $b=$elem.Current.BoundingRectangle
        $left=$b.X-$r.x
        $top=$b.Y-$r.y
        $x=[int]($left+$b.Width/2)
        $y=[int]($top+$b.Height/2)
        if(!$elem.Current.IsEnabled -or $elem.Current.IsOffscreen -or $b.Width -le 0 -or $b.Height -le 0 -or
            $x -lt 0 -or $y -lt 0 -or $x -ge $r.w -or $y -ge $r.h){throw "Invalid button bounds for $key"}
        Write-LakeTrace 'hit' @{name=$key;kind='Button';rect=@($left,$top,$b.Width,$b.Height)}
        @{label=$key;x=$x;y=$y;xy=(($y -shl 16) -bor $x);foreground=(Get-LakeState).foreground}
    })
    if($hits.Count -ne 2 -or !$hits[0].foreground -or !$hits[1].foreground -or $hits[0].xy -eq $hits[1].xy){
        throw 'Expected separate click and hover positions in the foreground'
    }
    Write-LakeTrace 'click' $hits[0]
    Write-LakeTrace 'hover-and-leave' $hits[1]
    Assert-LakeHandle
    [LakeWin]::ClickThenLeave($h,$hits[0].xy,$hits[1].xy)
    Start-Sleep -Milliseconds 430
}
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
    Open-RoomControl '设置' '湖畔晚风（合成版）'
    Save-LakePage home
    Open-RoomControl '直播间' '声音'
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
