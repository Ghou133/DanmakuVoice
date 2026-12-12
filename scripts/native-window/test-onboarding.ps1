#requires -Version 7.0
# No sign-in, no local account. Verify both directions and the remembered skip.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
    [int]$Width=1040,[int]$Height=740)
$ErrorActionPreference='Stop'
$capture=Join-Path $PSScriptRoot 'frames.ps1'
$opts=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode='Direct';Visible=$true;Width=$Width;Height=$Height}
& "$PSScriptRoot\window.ps1" @opts -Test {
    . $capture
    Set-LakeFront
    Save-LakePage welcome
    Save-LakeSequence loginOpening 1100 {Invoke-LakeClick '开始' -Delay 0}
    Save-LakePage login
    [void](Find-LakeNode '开始哔哩哔哩登录' Button)
    Invoke-LakeClick 'English'
    Save-LakePage loginEn
    Save-LakeSequence loginBack 1050 {Invoke-LakeClick 'Back' -Delay 0}
    Save-LakePage welcomeEn
    Invoke-LakeClick 'Toggle light or dark theme' -Delay 1320
    Save-LakePage dayEn
    Invoke-LakeClick 'Start' -Delay 1060
    Save-LakePage loginDayEn
    Invoke-LakeClick '简体中文'
    Save-LakePage loginDay
    Invoke-LakeClick '返回' -Delay 910
    Save-LakePage day
    [void](Find-LakeNode '开始' Button)
    Invoke-LakeClick '进入湖面，下次直接打开'
    Save-LakePage lake 540
    [void](Find-LakeNode '选择声音' Button)
}
& "$PSScriptRoot\window.ps1" @opts -Reopen -Test {
    [void](Find-LakeNode '设置' Button)
    [void](Find-LakeNode '选择声音' Button)
    Save-LakePage remembered
}
