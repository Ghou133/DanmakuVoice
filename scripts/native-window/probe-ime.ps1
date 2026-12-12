#requires -Version 7
# Observe only the temporary application's own input-language context. No
# global input, keyboard layout change, conversion-mode change or IME UI reads.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Exe,
      [Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
& "$PSScriptRoot\window.ps1" -Mode Direct -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test {
    function Get-CompositionState {
        Assert-LakeHandle $h
        if(!(Get-LakeState).foreground){throw 'Lost foreground during composition check'}
        $nodes=@(Get-LakeEntries)
        $fields=@($nodes|Where-Object {$_.name -ceq '观众名字' -and $_.kind -eq 'Edit'})
        $preedit=@($nodes|Where-Object {$_.name -ceq '放弃未保存草稿' -and !$_.off})
        $lang=[LakeWin]::GetKeyboardLayout([LakeWin]::ThreadId($h)).ToInt64() -band 65535
        $defaultIme=[LakeWin]::ImmGetDefaultIMEWnd($h)
        $open=$conversion=$null
        if($defaultIme -ne [IntPtr]::Zero -and [LakeWin]::Owner($defaultIme) -eq $p.Id){
            $open=[LakeWin]::SendMessageW($defaultIme,0x283,5,0).ToInt64()
            $conversion=[LakeWin]::SendMessageW($defaultIme,0x283,1,0).ToInt64()
        }
        [ordered]@{
            language=$lang; open=$open; conversion=$conversion
            composing=($preedit.Count -eq 1); field=($fields.Count -eq 1)
            focus=($fields.Count -eq 1 -and $fields[0].focus)
            length=if($fields.Count){([string]$fields[0].value).Length}
        }
    }
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开' -Delay 750
    Invoke-LakeClick '设置' -Delay 740
    Invoke-LakeClick '观众与读法' -Delay 600
    Invoke-LakeClick '添加观众' -Delay 580
    $initialState=Get-CompositionState
    Write-LakeTrace 'ime-before' $initialState
    if(!$initialState.focus -or $initialState.length -or $initialState.composing){
        throw 'Missing focused empty name editor'
    }
    if(($initialState.language -band 1023) -ne 4 -or $initialState.open -ne 1){
        Write-LakeTrace 'ime-observation' 'No open Chinese IME on test HWND'
        throw 'Preedit check blocked. No open Chinese input method on the test window.'
    }
    foreach($vk in 78,73,72,65,79){
        if(!(Get-LakeState).foreground){throw 'Lost foreground before IME key'}
        Send-LakeKey $vk
    }
    Save-LakePage composing 280
    $typed=Get-CompositionState
    Write-LakeTrace 'ime-after-input' $typed
    Send-LakeKey 27 330
    Save-LakePage escape1
    $cleared=Get-CompositionState
    Write-LakeTrace 'ime-after-escape' $cleared
    if(!$typed.composing){
        Write-LakeTrace 'ime-observation' 'No preedit. Not evidence of candidate handling.'
        throw 'Preedit check blocked. Only direct text was received.'
    }
    if(!$typed.focus -or !$cleared.focus -or $cleared.length -or $cleared.composing){
        throw 'First Escape should clear preedit and keep the editor open'
    }
    Send-LakeKey 27 330
    Save-LakePage escape2
    $dismissed=Get-CompositionState
    if($dismissed.field){throw 'Second Escape did not dismiss the empty draft'}
    Write-LakeTrace 'ime-observation' 'Preedit and two Escapes observed on target. Candidate UI not captured.'
}
