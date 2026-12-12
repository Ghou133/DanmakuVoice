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
    Send-LakeKey 35 50
    Send-LakeKey 8 50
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
