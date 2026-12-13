#requires -Version 7.0
# Exercise text selection and foreground transfers in two isolated project
# windows. Never use global input or desktop capture. All keys target the app.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [ValidateRange(1,10)][int]$Cycles=3,[switch]$Narrow)
$ErrorActionPreference='Stop'
$testFolder=$PSScriptRoot
$size=if($Narrow){@{Width=780;Height=580}}else{@{Width=1040;Height=740}}
& "$testFolder\window.ps1" -Mode Direct -Exe $Exe -OutputDirectory $OutputDirectory -Visible @size -Test {
    . "$testFolder\foreground-peer.ps1"
    . "$testFolder\frames.ps1"
    if($si.ArgumentList.Count -or $profileRoot -cne (Join-Path $root 'app')){throw 'Expected plain portable launch'}
    Set-LakeFront
    Save-LakePage welcome
    Invoke-LakeClick '进入湖面，下次直接打开' -Delay 680
    Save-LakePage lake
    Invoke-LakeClick '设置' -Delay 870
    Save-LakePage settings
    Invoke-LakeClick '观众与读法' -Delay 610
    Invoke-LakeClick '添加观众' -Delay 590
    $name='观众名字'
    $target='draftr123'
    $chosen='r123'
    function Assert-Draft([string]$Text,[bool]$Selection,[bool]$Focus) {
        $edit=@(Get-LakeEntries|Where-Object {$_.name -ceq $name -and $_.kind -ceq 'Edit'})
        if($edit.Count -ne 1 -or $edit[0].value -cne $Text -or
            ($Focus -and !$edit[0].focus) -or ($Selection -and $edit[0].selection -cnotcontains $chosen)){
            throw "Draft or selection changed. Expected $Text, selection=$Selection, focus=$Focus."
        }
        return $edit[0]
    }
    [void](Assert-Draft '' $false $true)
    $typed=''
    foreach($c in $target.ToCharArray()){
        if(!(Get-LakeState).foreground){throw 'Lost foreground while typing'}
        Send-LakeKey ([int][char]::ToUpperInvariant($c)) 65
        $typed+=$c
        [void](Assert-Draft $typed $false $true)
    }
    $field=Find-LakeNode $name Edit
    $tp=$field.GetCurrentPattern([Windows.Automation.TextPattern]::Pattern)
    $range=$tp.DocumentRange.Clone()
    $shifted=$range.MoveEndpointByUnit([Windows.Automation.Text.TextPatternRangeEndpoint]::Start,
        [Windows.Automation.Text.TextUnit]::Character,5)
    if($shifted -ne 5){throw 'Failed to address the last four characters'}
    $range.Select()
    Start-Sleep -Milliseconds 250
    $peer=[LakePeer]::new()
    function Check-Transfer([string]$Step,[bool]$Away,[bool]$Iconic=$false,[bool]$Snap=$true) {
        Assert-LakeHandle
        $state=Get-LakeState
        $other=[LakeWin]::GetForegroundWindow() -eq $peer.Handle
        if([LakeWin]::Owner($peer.Handle) -ne $PID -or $Away -ne $other -or
           $state.foreground -eq $Away -or !$state.visible -or $state.iconic -ne $Iconic){
            Write-LakeTrace 'transfer-mismatch' @{step=$Step;main=$state;peer=$peer.Handle.ToInt64();peerForeground=$other}
            throw "Unexpected desktop state at $Step"
        }
        if(!$Away){Assert-LakeKeyboardFocus $Step}
        $edit=Assert-Draft $target $true (!$Away)
        Write-LakeTrace 'transfer' ([ordered]@{step=$Step;main=$state;peer=$peer.Handle.ToInt64()
            peerForeground=$other;draft=$edit.value;selection=$edit.selection;focus=$edit.focus})
        if($Snap){Save-LakePage $Step}
    }
    function Return-FromPeer {
        Hide-ResidentPeer
        Set-LakeFront
        Start-Sleep -Milliseconds 160
    }
    try {
        Check-Transfer selected $false
        Show-ResidentPeer $false
        Check-Transfer away $true
        Return-FromPeer
        Check-Transfer returned $false
        foreach($i in 1..$Cycles){
            Show-ResidentPeer $false
            Check-Transfer "out-$i" $true $false $false
            Return-FromPeer
            Check-Transfer "in-$i" $false $false $false
        }
        Show-ResidentPeer $false
        # SW_SHOWMINNOACTIVE preserves the already active peer. SW_MINIMIZE
        # activates the next top-level window, even when this HWND is inactive.
        [void][LakeWin]::ShowWindow($h,7)
        Write-LakeTrace 'minimize' @{main=Get-LakeState;peerForeground=([LakeWin]::GetForegroundWindow() -eq $peer.Handle)}
        Start-Sleep -Milliseconds 470
        Check-Transfer minimized $true $true
        [void][LakeWin]::ShowWindow($h,9)
        Return-FromPeer
        Check-Transfer restored $false
        Send-LakeKey 65 200
        [void](Assert-Draft 'drafta' $false $true)
        Save-LakePage replaced
        Send-LakeKey 9 240
        if(!(Find-LakeNode '读法' Edit).Current.HasKeyboardFocus){throw 'Tab missed pronunciation'}
        Send-LakeKey 66 150
        [void](Assert-Draft 'drafta' $false $false)
        Save-LakePage pronunciation
        Send-LakeKey 27 560
        [void](Find-LakeNode '添加观众' Button)
        if(Get-LakeEntries|Where-Object {$_.name -like '编辑读法*' -or $_.name -eq $name}){throw 'Esc did not cancel only the new viewer'}
        Save-LakePage cancelled
        Save-LakeSequence close 680 {Invoke-LakeClick '关闭设置' -Delay 0}
        [void](Find-LakeNode '选择声音' Button)
        Save-LakePage closed
        if(!(Get-LakeState).foreground -or (Get-LakeAuth).modules.Count){throw 'No focused native lake on return'}
    }finally{$peer.Dispose()}
}
