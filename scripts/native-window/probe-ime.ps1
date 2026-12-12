#requires -Version 7
# Observe only the temporary application's own input-language context. No
# global input, keyboard layout change, conversion-mode change or IME UI reads.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Exe,
      [Parameter(Mandatory)][string]$OutputDirectory,
      [switch]$SeedComposition,
      [switch]$TestRepeat)
$ErrorActionPreference='Stop'
if($TestRepeat -and !$SeedComposition){throw 'Repeat test requires a seeded composition'}
$prepare={if($SeedComposition){$si.Environment['DANMAKUVOICE_TEST_PREEDIT']='1'}}
& "$PSScriptRoot\window.ps1" -Mode Direct -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Prepare $prepare -Test {
    function Invoke-PreeditProbe([int]$Request){
        Assert-LakeHandle $h
        if(!(Get-LakeState).foreground){throw 'Lost foreground before preedit request'}
        $reply=[LakeWin]::SendMessageW($h,(0x8000+347),$Request,0).ToInt64()
        Write-LakeTrace 'synthetic-preedit' @{request=$Request;result=$reply}
        if($reply -lt 0){throw "Preedit probe unavailable. Result $reply"}
        $reply
    }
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
    $prefix=if($TestRepeat){'mi'}else{''}
    if($prefix){
        foreach($letter in $prefix.ToCharArray()){Send-LakeKey ([int][char]::ToUpperInvariant($letter)) 100}
        Start-Sleep -Milliseconds 220
        $name=Get-LakeEntries|Where-Object {$_.name -ceq '观众名字' -and $_.kind -eq 'Edit'}
        if(!$name.focus -or $name.value -cne $prefix){throw 'Lost existing draft before composition'}
    }
    if($SeedComposition){
        # Explicit QA-only path. Ask the focused HWND's native IME for
        # a preedit, then a candidate list. Never infer visible candidates
        # from an active input language or the synthetic preedit alone.
        if((Invoke-PreeditProbe 0) -ne 1){throw 'The QA preedit was not accepted by IMM'}
        Start-Sleep -Milliseconds 380
        $opened=Invoke-PreeditProbe 1
        Start-Sleep -Milliseconds 260
        $lists=Invoke-PreeditProbe 2
        Write-LakeTrace 'candidate-report' @{open=$opened;lists=$lists}
    }else{
        foreach($vk in 78,73,72,65,79){
            if(!(Get-LakeState).foreground){throw 'Lost foreground before IME key'}
            Send-LakeKey $vk
        }
    }
    Save-LakePage composing 280
    $typed=Get-CompositionState
    Write-LakeTrace 'ime-after-input' $typed
    if($TestRepeat){
        $scan=[LakeWin]::MapVirtualKey(27,0) -shl 16
        Send-LakeMessage 0x100 27 ($scan -bor 1)
        Start-Sleep -Milliseconds 350
        Send-LakeMessage 0x100 27 ($scan -bor 0x40000001)
        Start-Sleep -Milliseconds 80
        Send-LakeMessage 0x101 27 ($scan -bor 0xc0000001)
        Write-LakeTrace 'ime-repeat' @{down=2;up=1}
        Start-Sleep -Milliseconds 300
    }else{Send-LakeKey 27 330}
    Save-LakePage escape1
    $cleared=Get-CompositionState
    Write-LakeTrace 'ime-after-escape' $cleared
    if(!$typed.composing){
        Write-LakeTrace 'ime-observation' 'No preedit. Not evidence of candidate handling.'
        throw 'Preedit check blocked. Only direct text was received.'
    }
    $restored=Get-LakeEntries|Where-Object {$_.name -ceq '观众名字' -and $_.kind -eq 'Edit'}
    if(!$typed.focus -or $typed.length -le $prefix.Length -or !$cleared.focus -or
       $cleared.length -ne $prefix.Length -or $restored.value -cne $prefix -or $cleared.composing){
        throw 'First Escape should clear preedit and keep the editor open'
    }
    Send-LakeKey 27 330
    Save-LakePage escape2
    $dismissed=Get-CompositionState
    if($dismissed.field){throw 'Second Escape did not dismiss the draft'}
    [void](Find-LakeNode '添加观众' Button)
    if(Get-LakeEntries|Where-Object name -like '编辑读法*'){throw 'Cancelled draft was saved'}
    Write-LakeTrace 'ime-observation' @{synthetic=[bool]$SeedComposition;repeat=[bool]$TestRepeat;cleared=$true;dismissed=$true;candidateUiCaptured=$false}
}
