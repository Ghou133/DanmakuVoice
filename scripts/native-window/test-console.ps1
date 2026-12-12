#requires -Version 7.0
# Synthetic signed-in peer on loopback only. No external account, broadcast,
# stream credentials or microphone. No start/stop action in this window test.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$testFolder=$PSScriptRoot
& "$testFolder\window.ps1" -Mode Bench -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Width 780 -Height 580 -Test {
    . "$testFolder\resident.ps1"
    function Assert-ConsoleTitle([string]$Title){
        $value=(Get-LakeEntries | Where-Object {$_.name -eq '直播标题' -and $_.kind -eq 'Edit'}).value
        if($value -cne $Title){throw "Unexpected title $value"}
    }
    Set-LakeFront
    Invoke-LakeClick '设置'
    Invoke-LakeClick '直播间'
    Invoke-LakeClick '开播台'
    Save-LakePage intro 800
    Invoke-LakeClick '读取本人直播间'
    Save-LakePage live 750
    Assert-ConsoleTitle '湖边听雨 · 一起看星星'
    $first=(Find-LakeNode '分区' ComboBox).Current.BoundingRectangle
    $second=(Find-LakeNode '子分区' ComboBox).Current.BoundingRectangle
    if($first.X -ne $second.X -or $first.Width -ne $second.Width -or $first.Height -lt 30){throw 'Inconsistent category targets'}
    Invoke-LakeClick '直播标题' Edit -Fraction 0.75
    Send-LakeKey 35 45
    Send-LakeKey 49 80
    Save-LakePage edit
    Assert-ConsoleTitle '湖边听雨 · 一起看星星1'
    Invoke-LakeClick '分区' ComboBox
    Save-LakePage list
    Invoke-LakeClick '单机游戏'
    Save-LakePage long
    Invoke-LakeClick '子分区' ComboBox
    [void](Find-LakeNode '独立游戏与很长的自定义分区名称' Button)
    Save-LakePage nested
    Send-LakeKey 27 440
    Invoke-LakeClick '取消更改'
    Save-LakePage cancelled
    Assert-ConsoleTitle '湖边听雨 · 一起看星星'
    if(Get-LakeEntries | Where-Object name -eq '保存标题与分区'){throw 'Cancelled edit stayed dirty'}
    Invoke-LakeClick '分区' ComboBox
    Invoke-LakeClick '单机游戏'
    Invoke-LakeClick '保存标题与分区' -Delay 740
    Save-LakePage error
    [void](Find-LakeNode 'B站接口返回错误码 -400 [DV-B04]' Text)
    [void](Find-LakeNode '保存标题与分区' Button)
    Invoke-LakeClick '取消更改'
    Invoke-LakeClick '关闭开播台'
    Invoke-LakeClick '返回设置'
    Invoke-LakeClick '通用'
    Invoke-LakeClick '晨雾' RadioButton -Delay 900
    Invoke-LakeClick 'English'
    Send-LakeKey 27 520
    Invoke-LakeClick 'Live room'
    Invoke-LakeClick 'Broadcast console'
    Save-LakePage morning
    Invoke-LakeClick 'Category' ComboBox
    Save-LakePage english
    [void](Find-LakeNode '音乐' Button)
    [void](Find-LakeNode '单机游戏' Button)
}
