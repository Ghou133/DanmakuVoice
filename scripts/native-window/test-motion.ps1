#requires -Version 7.0
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$sequenceScript=Join-Path $PSScriptRoot 'frames.ps1'
& "$PSScriptRoot\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode Direct -Visible -Test {
    . $sequenceScript
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Save-LakeSequence opening 1300 {Invoke-LakeClick '设置' -Delay 0}
    Save-LakeSequence readings 580 {Invoke-LakeClick '观众与读法' -Delay 0}
    Save-LakeSequence back 780 {Invoke-LakeClick '返回设置' -Delay 0}
    Save-LakeSequence closing 550 {Invoke-LakeClick '关闭设置' -Delay 0}
    Save-LakeSequence reverse 690 {Invoke-LakeClick '设置' -Delay 0} @{140={Send-LakeKey 27 0}}
    function Assert-Dismissed {
        if(Get-LakeEntries | Where-Object name -ceq '关闭设置'){throw 'Escape did not close the drawer'}
        [void](Find-LakeNode '选择声音' Button)
    }
    Assert-Dismissed
    Save-LakeSequence voice 540 {Invoke-LakeClick '选择声音' -Delay 0}
    Send-LakeKey 27 400
    Save-LakeSequence day 1370 {Invoke-LakeClick '切换到日间' -Delay 0}
    [void](Find-LakeNode '切换到夜间' Button)
    Save-LakeSequence night 1370 {Invoke-LakeClick '切换到夜间' -Delay 0}
    [void](Find-LakeNode '切换到日间' Button)
    # Empty history must stay at the surface. Exercise a populated dive in
    # the injected-room build, which is distinct from this shipping binary.
    Send-LakeKey 34 300
    [void](Find-LakeNode '选择声音' Button)
    Save-LakePage empty-history
    Invoke-LakeClick '设置'
    Invoke-LakeClick '播报规则'
    Invoke-LakeClick '播报哪些消息'
    Invoke-LakeClick '礼物最低金额（元）' Edit -Fraction 0.78
    Send-LakeKey 49
    Send-LakeKey 27 300
    $amount=Get-LakeEntries|Where-Object name -ceq '礼物最低金额（元）'
    if($amount.value -cne '5'){throw 'Escape did not cancel only the amount edit'}
    Save-LakePage cancelled
    Send-LakeKey 27 500
    [void](Find-LakeNode '声音' Button)
    Send-LakeKey 27 400
    Assert-Dismissed
    Save-LakePage final
}
