#requires -Version 7.0
# Narrow day theme. All room, permissions and playback data come from qa-resident.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use a fresh directory'}
$folder=$PSScriptRoot
& "$folder\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode Bench -Visible -Width 780 -Height 580 -Test {
    . "$folder\resident.ps1"
    . "$folder\resident-sampling.ps1"
    . "$folder\frames.ps1"
    Set-LakeFront
    Connect-ResidentRoom
    Invoke-LakeClick '设置'
    Invoke-LakeClick '通用'
    Invoke-LakeClick '晨雾' RadioButton -Delay 1100
    Invoke-LakeClick 'English'
    Send-LakeKey 27 640
    Invoke-LakeClick 'Close settings' -Delay 760
    $before=Send-ResidentCommand @{reset=$true;timeline=@(@(80,4,140),@(770,4,140))}
    Start-Sleep -Milliseconds 1820
    $check=Send-ResidentCommand @{dump=$true}
    Assert-ResidentCounts $before $check 8
    Save-LakePage lake
    Invoke-LakeClick '拾光 1008' -Delay 850
    Save-LakePage viewer
    [void](Find-LakeNode 'Follow default' Button)
    [void](Find-LakeNode 'Preview name' Button)
    [void](Find-LakeNode 'Manage voices' Button)
    if(Get-LakeEntries |Where-Object name -in @('10 minutes','Block','Moderator')){throw 'Moderation must start folded'}
    $r=[LakeWin]::Client($h)
    Send-LakeWheel -480 ($r.w-310) ($r.h-246)
    Save-LakePage bottom
    Invoke-LakeClick 'Room moderation' -Delay 1130
    Send-LakeWheel -1440 ($r.w-310) ($r.h-246)
    Save-LakePage permissions
    foreach($name in '10 minutes','1 hour','1 day','Block','Moderator'){
        if((Find-LakeNode $name).Current.IsEnabled){throw "$name enabled without permission"}
    }
    [void](Find-LakeNode 'This account has no moderation access here or permissions could not be verified.' Text)
    Send-LakeWheel 1440 ($r.w-310) ($r.h-245)
    Invoke-LakeClick 'Pronounce as' Edit
    Send-LakeKey 82 70
    Send-LakeKey 73 50
    Invoke-LakeClick '映月 dots.tts' -Delay 810
    Save-LakePage saved
    if((Get-LakeEntries|Where-Object kind -eq 'Edit').value -cne 'ri'){throw 'Saved reading did not survive voice selection'}
    Invoke-LakeClick 'Room moderation' -Delay 540
    if(Get-LakeEntries |Where-Object name -in @('1 hour','Block','Moderator')){throw 'Folded moderation remains accessible'}
    Invoke-LakeClick 'Pronounce as' Edit
    if(!(Find-LakeNode 'Pronounce as' Edit).Current.HasKeyboardFocus){throw 'Reading editor did not get focus'}
    Send-LakeKey 27 450
    Save-LakePage firstEscape
    if((Find-LakeNode 'Pronounce as' Edit).Current.HasKeyboardFocus){throw 'First Escape should leave the editor'}
    if((Get-LakeEntries|Where-Object kind -eq 'Edit').value -cne 'ri'){throw 'First Escape discarded a saved reading'}
    Send-LakeKey 27 640
    Save-LakePage archive
    $entries=Get-LakeEntries
    if($entries|Where-Object name -eq 'Viewer card'){throw 'Second Escape should return to history'}
    if(!($entries|Where-Object {$_.kind -eq 'Button' -and $_.name -like '拾光 1008 *' -and $_.focus})){throw 'Missing origin row focus'}
    Assert-ResidentCounts $check (Send-ResidentCommand @{dump=$true}) 0
}
