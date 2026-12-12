#requires -Version 7.0
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
$base=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode='Direct';Visible=$true;Width=780;Height=580}
& "$PSScriptRoot\window.ps1" @base -Test {
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    Invoke-LakeClick '观众与读法'
    Save-LakePage readings
    Invoke-LakeClick '添加观众'
    Save-LakePage editing
    if(!(Get-LakeEntries | Where-Object {$_.name -eq '观众名字' -and $_.focus})){throw 'Focus lost after the book folded'}
    Send-LakeKey 65
    Send-LakeKey 9
    Send-LakeKey 66
    Save-LakePage draft
    Invoke-LakeClick '取消'
    Save-LakePage cancelled
    if(Get-LakeEntries|Where-Object name -like '编辑读法*'){throw 'cancel unexpectedly saved a reading'}
    Invoke-LakeClick '添加观众'
    Send-LakeKey 65
    Send-LakeKey 9
    Send-LakeKey 66
    Invoke-LakeClick '完成'
    Save-LakePage saved
    [void](Find-LakeNode '编辑读法: a' Button)
    Invoke-LakeClick '编辑读法: a'
    Save-LakePage ready
    Invoke-LakeClick '取消'
    Invoke-LakeClick '关闭设置'
}
& "$PSScriptRoot\window.ps1" @base -Reopen -Test {
    Set-LakeFront
    Invoke-LakeClick '设置'
    Invoke-LakeClick '观众与读法'
    Invoke-LakeClick '编辑读法: a'
    Save-LakePage reopened
    $field=Get-LakeEntries|Where-Object {$_.name -ceq '读法' -and $_.kind -eq 'Edit'}
    if($field.value -cne 'b'){throw 'Reading did not persist'}
    Invoke-LakeClick '取消'
    Invoke-LakeClick '关闭设置'
}
