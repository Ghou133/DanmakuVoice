#requires -Version 7.0
# Click the playing sender while eight newer messages fill the visible history.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$folder=$PSScriptRoot
& "$folder\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode Bench -Visible -Test {
    . "$folder\resident.ps1"
    . "$folder\resident-sampling.ps1"
    Connect-ResidentRoom
    $prior=Send-ResidentCommand @{reset=$true;timeline=@(@(100,1,2600),@(400,8,100))}
    Start-Sleep -Milliseconds 780
    $live=Send-ResidentCommand
    Write-LakeTrace 'burst' $live
    if($live.live.history.messages -ne 9 -or !$live.playing -or $live.pending -ne 8){throw 'Expected one active sender and eight queued messages'}
    Save-LakePage burst
    Invoke-LakeClick '拾光 1001' Button -Delay 680
    Save-LakePage card
    [void](Find-LakeNode 'UID 1001' Text)
    Start-Sleep -Milliseconds 2400
    $done=Send-ResidentCommand @{dump=$true}
    Assert-ResidentCounts $prior $done 9
    Save-LakePage stable
    [void](Find-LakeNode 'UID 1001' Text)
    if(Get-LakeEntries |Where-Object name -eq 'UID 1009'){throw 'wrong viewer after the queue drained'}
}
