#requires -Version 7.0
# A muted gain is zero on the UI. A track pointer, keyboard, a cancelled
# value, a real release and reopen must agree with the control's range.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$pass=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode='Direct';Visible=$true;Width=780;Height=580}
& "$PSScriptRoot\window.ps1" @pass -Test {
Set-LakeFront
Invoke-LakeClick '进入湖面，下次直接打开'
Invoke-LakeClick '设置'
Invoke-LakeClick '通用' -Delay 720
function Get-LakeGain {
 $n=Find-LakeNode '播报音量' Slider
 $rg=$n.GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern).Current
 Write-LakeTrace 'gain' @($rg.Minimum,$rg.Maximum,$rg.Value)
 return [int]$rg.Value
}
$cur=Get-LakeGain
Invoke-LakeClick '静音' CheckBox
Save-LakePage mute
$muted=Get-LakeGain
Invoke-LakeClick '播报音量' Slider -Fraction .67 -Delay 700
$clicked=Get-LakeGain
Save-LakePage gain
Send-LakeKey 39 640
$inc=Get-LakeGain
Save-LakePage keyed

if($cur -le 0 -or $muted -ne 0 -or $clicked -notin 65..73 -or $inc -ne ($clicked+1)){
    throw "Volume or key changed incorrectly $cur $muted $clicked $inc"
}
function Send-GainDrag([bool]$Escape){
    $c=[LakeWin]::Client($h)
    $bounds=(Find-LakeNode '播报音量' Slider).Current.BoundingRectangle
    $y=[int]($bounds.Y-$c.y+$bounds.Height/2) -shl 16
    $from=$y -bor [int]($bounds.X-$c.x+$bounds.Width*.73)
    $to=$y -bor [int]($bounds.X-$c.x+$bounds.Width*.36)
    Write-LakeTrace 'drag' @{start=$from;end=$to;escape=$Escape}
    Send-LakeMessage 0x200 0 $from
    Send-LakeMessage 0x201 1 $from
    Start-Sleep -Milliseconds 110
    Send-LakeMessage 0x200 1 $to
    Start-Sleep -Milliseconds 140
    if((Get-LakeGain) -notin 30..38){throw 'Drag preview failed'}
    if($Escape){Send-LakeKey 27}
    Send-LakeMessage 0x202 0 $to
    Start-Sleep -Milliseconds 660
}
Send-GainDrag $true
Save-LakePage cancel
if((Get-LakeGain) -ne $inc){throw 'Escape delivered to drawer or changed the gain'}
Send-GainDrag $false
Save-LakePage set
$final=Get-LakeGain
if($final -notin 30..38){throw 'Release did not submit gain'}
Set-Content "$root\final.txt" $final
}
& "$PSScriptRoot\window.ps1" @pass -Reopen -Test {
    Set-LakeFront
    Invoke-LakeClick '设置'
    Invoke-LakeClick '通用'
    Save-LakePage reopened
    $g=(Find-LakeNode '播报音量' Slider).GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern).Current.Value
    if($g -ne [int](Get-Content "$root\final.txt")){throw 'Reopened gain mismatch'}
    if((Get-LakeEntries | Where-Object name -eq '静音').checked -ne 'Off'){throw 'Still muted'}
}
