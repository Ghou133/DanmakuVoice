#requires -Version 7.0
# Real hits, UI Automation state and reopen on private portable profiles.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$pass=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode='Direct';Visible=$true}
& "$PSScriptRoot\window.ps1" @pass -Test {
    function Assert-Option([string]$label,[string]$want){
        $entry=Get-LakeEntries|Where-Object {$_.name -ceq $label -and $_.kind -eq 'CheckBox'}
        if(!$entry -or $entry.checked -cne $want -or $entry.off -or !$entry.enabled -or
          $entry.box[3] -lt (30*[LakeWin]::GetDpiForWindow($h)/96.)){throw "Check box $label expected $want. Actual $($entry.checked)"}
    }
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    Invoke-LakeClick '通用'
    Save-LakePage general
    $r=[LakeWin]::Client($h)
    $scale=[LakeWin]::GetDpiForWindow($h)/96.0
    # Verify the ordinary portable name resolves to a usable setting. This is
    # a read-only observation. Never click it or change the host at sign-in.
    $startup=@(Get-LakeEntries | Where-Object { $_.kind -eq 'CheckBox' -and $_.name -ceq '开机时启动' })
    if($startup.Count -ne 1 -or !$startup[0].enabled -or $startup[0].off -or
       $startup[0].checked -notin @('Off','On') -or $startup[0].box[3] -lt 30*$scale){
        throw 'Packaged startup control is missing, clipped or unavailable'
    }
    $version=@(Get-LakeEntries | Where-Object { $_.kind -eq 'Button' -and $_.name -match '^超绝可爱弹幕姬 [0-9]+\.' })
    if($version.Count -ne 1 -or $version[0].box[3] -lt 39*$scale -or
       ($version[0].box[1]+$version[0].box[3]) -gt ($r.h-30*$scale)) {
        throw 'Version footer clipped in the standard sheet'
    }
    $speech=(Get-LakeEntries|Where-Object name -ceq '播报弹幕').checked
    $mute=(Get-LakeEntries|Where-Object name -ceq '静音').checked
    Assert-Option '播报弹幕' $speech
    Assert-Option '静音' $mute
    foreach($item in @(@('播报弹幕',$speech),@('静音',$mute))){
        $label,$before=$item
        $other=if($before -eq 'Off'){'On'}else{'Off'}
        Invoke-LakeClick $label CheckBox -Fraction 0.07
        Assert-Option $label $other
        Invoke-LakeClick $label CheckBox -Fraction 0.91
        Assert-Option $label $before
    }
    Invoke-LakeClick '返回设置'
    Invoke-LakeClick '播报规则'
    Save-LakePage index
    Invoke-LakeClick '关键词音效'
    [void](Find-LakeNode '从电脑选择音频' Button)
    Save-LakePage sounds
    Invoke-LakeClick '礼物连送'
    Save-LakePage group
    Assert-Option '合并连续赠送的礼物' 'Off'
    # Timing now starts folded when grouping is off. Confirm both edges
    # of the actual disclosure, its hit size and the three editor values.
    $fold=@(Get-LakeEntries|Where-Object {$_.name -ceq '合并等待时间' -and $_.kind -eq 'Button'})
    $dpi=[LakeWin]::GetDpiForWindow($h)/96.
    if($fold.Count -ne 1 -or $fold[0].off -or !$fold[0].enabled -or
       $fold[0].box[2] -lt 300*$dpi -or $fold[0].box[3] -lt 30*$dpi){throw 'Missing timing disclosure or narrow hit area'}
    function Assert-Timing([bool]$expanded){
        $fields=@(Get-LakeEntries|Where-Object {$_.kind -eq 'Edit' -and $_.name -in '初始等待（秒）','每次延长（秒）','最长等待（秒）'})
        if(!$expanded){
            if($fields.Count){throw 'Timing editors remained active while folded'}
            return
        }
        if($fields.Count -ne 3 -or ($fields.value -join ',') -cne '1.5,0.5,5' -or
           @($fields|Where-Object {$_.off -or !$_.enabled}).Count){throw "Timing inputs missing or changed ($($fields.value))"}
    }
    Assert-Timing $false
    Invoke-LakeClick '合并等待时间' -Fraction 0.07
    Assert-Timing $true
    Save-LakePage timing
    Invoke-LakeClick '合并等待时间' -Fraction 0.94
    Assert-Timing $false
    Invoke-LakeClick '合并等待时间' -Fraction 0.94
    Assert-Timing $true
    Set-LakeFront
    Invoke-LakeClick '最长等待（秒）' Edit -Fraction 0.85
    Send-LakeKey 35 50
    Send-LakeKey 8 50
    Send-LakeKey 48 90
    Save-LakePage invalid
    if((Find-LakeNode '保存时间' Button).Current.IsEnabled){throw 'Invalid maximum was accepted'}
    Invoke-LakeClick '放弃修改'
    if((Get-LakeEntries|Where-Object name -ceq '最长等待（秒）').value -ne '5'){throw 'Discard lost original seconds'}
    Set-LakeFront
    Invoke-LakeClick '最长等待（秒）' Edit -Fraction 0.85
    $field=Get-LakeEntries|Where-Object {$_.kind -ceq 'Edit' -and $_.name -ceq '最长等待（秒）'}
    Write-LakeTrace 'timing-selection' $field
    if(!$field.focus -or $field.selection -notcontains '5'){throw 'First click must select the current seconds'}
    Send-LakeKey 56 90
    Set-LakeFront
    Invoke-LakeClick '合并连续赠送的礼物' CheckBox -Fraction 0.93
    Assert-Option '合并连续赠送的礼物' 'On'
    if((Get-LakeEntries|Where-Object name -ceq '最长等待（秒）').value -ne '8'){throw 'Combining timing and toggle lost time'}
    Save-LakePage configured
    [void](Find-LakeNode '撤销' Button)
    if(Get-LakeEntries|Where-Object name -eq '返回草稿'){throw 'Draft was still pending'}
    Invoke-LakeClick '礼物连送'
    Invoke-LakeClick '规则预览'
    Save-LakePage sample
    Invoke-LakeClick '礼物'
    Invoke-LakeClick '检查已保存规则'
    Save-LakePage outcome
    Invoke-LakeClick '关闭设置'
}
& "$PSScriptRoot\window.ps1" @pass -Reopen -Width 780 -Height 580 -Test {
    Set-LakeFront
    Invoke-LakeClick '设置'
    Invoke-LakeClick '播报规则'
    Invoke-LakeClick '礼物连送'
    $r=[LakeWin]::Client($h)
    Send-LakeWheel -240 ($r.w-350) ($r.h-290)
    Save-LakePage reopened
    $form=Get-LakeEntries
    if(($form|Where-Object name -ceq '最长等待（秒）').value -cne '8' -or
       ($form|Where-Object {$_.name -ceq '合并连续赠送的礼物' -and $_.kind -ceq 'CheckBox'}).checked -cne 'On'){throw 'Combined edit not persisted'}
    Invoke-LakeClick '关闭设置'
}
