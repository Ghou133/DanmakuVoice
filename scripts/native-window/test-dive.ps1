#requires -Version 7.0
# Synthetic room only. Wakes and frame times belong to the separate resident benchmark.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [switch]$Morning)
$ErrorActionPreference='Stop'
$testFolder=$PSScriptRoot
$width=if($Morning){780}else{1040}
$height=if($Morning){580}else{740}
& "$testFolder\window.ps1" -Mode Bench -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Width $width -Height $height -Test {
    . "$testFolder\resident.ps1"
    . "$testFolder\frames.ps1"
    . "$testFolder\resident-sampling.ps1"
    Connect-ResidentRoom
    if($Morning){
        Invoke-LakeClick '设置'
        Invoke-LakeClick '通用'
        Invoke-LakeClick '晨雾' RadioButton -Delay 1000
        Invoke-LakeClick 'English'
        Send-LakeKey 27 570
        Invoke-LakeClick 'Close settings' -Delay 760
    }
    $start=Send-ResidentCommand @{reset=$true;timeline=@(@(80,4,140),@(770,4,140))}
    Start-Sleep -Milliseconds 1820
    $check=Send-ResidentCommand @{dump=$true}
    Assert-ResidentCounts $start $check 8
    $link=if($Morning){'8 messages rest in the lake'}else{'8 句沉在湖里'}
    $back=if($Morning){'Back to the surface'}else{'回到水面'}
    function Assert-Archive {
        [void](Find-LakeNode $back Button)
        $top=@(Get-LakeEntries|Where-Object {$_.kind -ceq 'Button' -and $_.name -like '拾光 1008 *' -and $_.name -like '*共潮生 · 8'})
        if($top.Count -ne 1){throw 'Latest history row not visible'}
        $dock=(Find-LakeNode '映月' Button).Current.BoundingRectangle
        $row=(Find-LakeNode $top[0].name Button).Current.BoundingRectangle
        if($dock.X -lt $row.Right){throw 'Voice switch covers the history list'}
    }
    $screen=[LakeWin]::Client($h)
    Save-LakePage lake
    Save-LakeSequence dive 870 {Send-LakeKey 34 0}
    Assert-Archive
    Save-LakePage history
    Save-LakeSequence up 820 {Send-LakeKey 33 0}
    [void](Find-LakeNode $link Button)
    Save-LakeSequence reverse 950 {Send-LakeKey 34 0} @{185={Send-LakeKey 33 0}}
    [void](Find-LakeNode $link Button)
    Invoke-LakeClick $link -Fraction 0.22 -Delay 850
    Assert-Archive
    Invoke-LakeClick $back -Fraction 0.17 -Delay 850
    [void](Find-LakeNode $link Button)
    Send-LakeWheel -120 ($screen.w*0.8) ($screen.h*0.32) 850
    Assert-Archive
    Send-LakeWheel 120 ($screen.w*0.8) ($screen.h*0.32) 850
    [void](Find-LakeNode $link Button)
    Save-LakePage returned
    if(!(Get-LakeState).foreground){throw 'Lost foreground during capture'}
    # dump takes the current input/PCM vectors. The cumulative counts must
    # remain unchanged and the next interval must have no extra playback.
    Assert-ResidentCounts $check (Send-ResidentCommand @{dump=$true}) 0
}
