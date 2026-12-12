#requires -Version 7.0
# Queue inspection is read-only. Changing tabs, scrolling to the last row
# and reopening the picker cannot skip a message or reset the FIFO.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,[switch]$Morning)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use a fresh directory'}
$folder=$PSScriptRoot
$size=if($Morning){@{Width=780;Height=580}}else{@{Width=1040;Height=740}}
& "$folder\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode Bench -Visible @size -Test {
    . "$folder\resident.ps1"
    . "$folder\resident-sampling.ps1"
    . "$folder\frames.ps1"
    Connect-ResidentRoom
    if($Morning){
        Invoke-LakeClick '设置'
        Invoke-LakeClick '通用'
        Invoke-LakeClick '晨雾' RadioButton -Delay 1000
        Invoke-LakeClick 'English'
        Send-LakeKey 27 600
        Invoke-LakeClick 'Close settings' -Delay 710
    }
    $queue=if($Morning){'Up next'}else{'待播'}
    $voices=if($Morning){'Voices'}else{'声音'}
    $preview=if($Morning){'Preview'}else{'试听'}
    $empty=if($Morning){'Nothing waiting to play'}else{'没有排队中的播报'}
    Save-LakeSequence open 600 {Invoke-LakeClick '映月' -Delay 0}
    Save-LakePage empty
    $play=(Find-LakeNode $preview Button).Current.BoundingRectangle
    $choice=(Find-LakeNode '映月' Button 1).Current.BoundingRectangle
    if($play.Width -lt 64 -or $play.Height -lt 64 -or $play.Left -lt $choice.Right){throw 'Preview and select targets must be distinct'}
    Invoke-LakeClick "$queue 0" -Delay 360 -Fraction 0.83
    [void](Find-LakeNode $empty Text)
    Invoke-LakeClick $voices -Delay 450 -Fraction 0.2
    $before=Send-ResidentCommand @{reset=$true;timeline=@(@(80,1,2600),@(120,8,380))}
    Save-LakePage next 370
    if(!(Get-LakeEntries |Where-Object {$_.kind -eq 'Text' -and $_.name -match '^(Now|当前) 拾光 1001 · .* · 1$'})){throw 'Wrong current speaker'}
    Invoke-LakeClick "$queue 8" -Delay 320
    Save-LakePage queued
    $head=(Find-LakeNode '1 · 拾光 1002 · 春江潮水连海平，海上明月共潮生 · 2' Text).Current.BoundingRectangle
    $lastName='8 · 拾光 1009 · 春江潮水连海平，海上明月共潮生 · 9'
    $r=[LakeWin]::Client($h)
    Send-LakeWheel -1680 ($head.X-$r.x+$head.Width/2) ($head.Y-$r.y+$head.Height/2) 390
    Save-LakePage last
    $bottom=(Find-LakeNode $lastName Text).Current.BoundingRectangle
    if($bottom.Y -lt $head.Y-4 -or $bottom.Bottom -gt $head.Bottom+2*$head.Height){throw 'Wheel did not reveal the last queued item'}
    Send-LakeKey 27 500
    Save-LakePage lake
    if(Get-LakeEntries |Where-Object name -eq $voices){throw 'Picker did not dismiss'}
    Invoke-LakeClick '映月' -Delay 720
    Save-LakePage during
    [void](Find-LakeNode $preview Button)
    Start-Sleep -Milliseconds 3870
    $check=Send-ResidentCommand @{dump=$true}
    Assert-ResidentCounts $before $check 9
    Invoke-LakeClick "$queue 0"
    Save-LakePage finished
    [void](Find-LakeNode $empty Text)
    if(Get-LakeEntries |Where-Object name -eq $lastName){throw 'A played message stayed in the queue'}
    Send-LakeKey 27 490
    if(!$Morning){
        Switch-ResidentRoom 78
        Invoke-LakeClick '映月' -Delay 620
        Invoke-LakeClick "$queue 0"
        Save-LakePage switched
        [void](Find-LakeNode $empty Text)
        if(Get-LakeEntries |Where-Object name -like '*拾光*'){throw 'Old room leaked into new picker'}
    }
}
