#requires -Version 7.0
# The launcher's LOCALAPPDATA points at each fresh sandbox. Use a synthetic
# v6 legacy store there, never ask Windows for the caller's profile.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use a new migration test directory'}
$base=(New-Item -ItemType Directory -Path $OutputDirectory).FullName
$window="$PSScriptRoot\window.ps1"
. "$PSScriptRoot\migration-fixture.ps1"
# A stopped WebView can leave committed changes in a 903-frame WAL.
# Exercise the ordinary desktop launch with the shared index and the Store
# location without an index. Do not create a replacement index in either.
foreach($variant in 'wal','store-bare-wal'){
    & $window -Exe $Exe -OutputDirectory "$base\$variant" -Mode Direct -Visible -Width 780 -Height 580 -Prepare {
        Invoke-SettingsFixture $root $variant
    } -Test {
        Set-LakeFront
        [void](Find-LakeNode '切换到夜间' Button)
        [void](Find-LakeNode '设置' Button)
        if(!(Get-LakeEntries|Where-Object name -like '已沿用旧版设置*')){throw "No WAL import notice for $variant"}
        if(Get-LakeEntries|Where-Object name -eq '重新读取'){throw 'WAL blocked startup'}
        Save-LakePage inherited
    }
    $which=if($variant -eq 'wal'){'migrated'}else{'store-migrated'}
    Invoke-SettingsFixture "$base\$variant" $which
}
# A real open-for-write handle is different from a leftover log. The exact
# same files should work once we release it. No database edits between tries.
$held=@{}
try {
    & $window -Exe $Exe -OutputDirectory "$base\locked-wal" -Mode Direct -Visible -Width 780 -Height 580 -Prepare {
        Invoke-SettingsFixture $root 'wal'
        $held.file=[IO.File]::Open("$root\local\DanmakuVoice\danmakuvoice.sqlite3-wal",'Open','Write','ReadWrite')
    } -Test {
        Set-LakeFront
        [void](Find-LakeNode 'DV-N04')
        Save-LakePage locked
        Invoke-LakeClick '重新读取' -Delay 760
        [void](Find-LakeNode '已重试 1 次，仍未成功  ·  DV-N04')
        Save-LakePage retried
        $held.file.Dispose()
        Invoke-SettingsFixture $root 'explicit'
        Invoke-LakeClick '重新读取' -Delay 760
        Invoke-LakeClick '关闭设置'
        [void](Find-LakeNode '切换到夜间' Button)
        Save-LakePage recovered
    }
} finally {
    if($held.file){$held.file.Dispose()}
}
Invoke-SettingsFixture "$base\locked-wal" 'migrated'
$normal=@{Exe=$Exe;OutputDirectory="$base\normal";Mode='Direct';Visible=$true}
& $window @normal -Prepare {Invoke-SettingsFixture $root 'install'} -Test {
    Set-LakeFront
    [void](Find-LakeNode '切换到夜间' Button)
    Save-LakePage inherited
    if(!(Get-LakeEntries|Where-Object name -like '已沿用旧版设置*')){throw 'Missing migration notice'}
    Invoke-LakeClick '设置'
    Invoke-LakeClick 'OBS 叠加层'
    Save-LakePage names
    Invoke-LakeClick '全部' -Delay 640
    Invoke-LakeClick '关闭设置'
}
Invoke-SettingsFixture $normal.OutputDirectory 'edited'
& $window @normal -Reopen -Test {
    Set-LakeFront
    [void](Find-LakeNode '切换到夜间' Button)
    if(Get-LakeEntries|Where-Object name -like '已沿用旧版设置*'){throw 'Reported migration twice'}
    Invoke-LakeClick '设置'
    Invoke-LakeClick 'OBS 叠加层'
    Save-LakePage reopened
    Invoke-LakeClick '关闭设置'
}
Invoke-SettingsFixture $normal.OutputDirectory 'edited'
& $window -Exe $Exe -OutputDirectory "$base\retry" -Mode Direct -Visible -Prepare {Invoke-SettingsFixture $root 'invalid'} -Test {
    Set-LakeFront
    [void](Find-LakeNode '使用空白档案' Button)
    [void](Find-LakeNode 'DV-N06')
    Save-LakePage incompatible
    foreach($n in 1,2){
        Invoke-LakeClick '重新读取' -Delay 610
        [void](Find-LakeNode "已重试 $n 次，仍未成功  ·  DV-N06")
        Save-LakePage "retry-$n"
        Invoke-SettingsFixture $root 'explicit'
    }
    Invoke-SettingsFixture $root 'repair'
    Invoke-LakeClick '重新读取' -Delay 760
    Invoke-LakeClick '关闭设置'
    [void](Find-LakeNode '切换到夜间' Button)
    Save-LakePage recovered
}
Invoke-SettingsFixture "$base\retry" 'migrated'
& $window -Exe $Exe -OutputDirectory "$base\skip" -Mode Direct -Visible -Prepare {Invoke-SettingsFixture $root 'invalid'} -Test {
    Set-LakeFront
    Invoke-LakeClick '使用空白档案' -Delay 780
    Invoke-LakeClick '进入湖面，下次直接打开'
}
Invoke-SettingsFixture "$base\skip" 'fresh'
& $window -Exe $Exe -OutputDirectory "$base\explicit" -Mode Account -Visible -Prepare {Invoke-SettingsFixture $root 'install'} -Test {
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
}
Invoke-SettingsFixture "$base\explicit" 'explicit'

# No package enumeration. Exercise the exact per-package location under
# the sandbox, with different, independently fingerprinted databases.
& $window -Exe $Exe -OutputDirectory "$base\store" -Mode Direct -Visible -Prepare {
    Invoke-SettingsFixture $root 'store-install'
} -Test {
    Set-LakeFront
    [void](Find-LakeNode '切换到夜间' Button)
    Save-LakePage inherited
}
Invoke-SettingsFixture "$base\store" 'store-migrated'
foreach($brokenStore in $false,$true){
    $name=if($brokenStore){'reselect'}else{'choice'}
    & $window -Exe $Exe -OutputDirectory "$base\$name" -Width 780 -Height 580 -Mode Direct -Visible -Prepare {
        Invoke-SettingsFixture $root 'install'
        if($brokenStore){Invoke-SettingsFixture $root 'store-invalid'}
        else{Invoke-SettingsFixture $root 'store-install'}
    } -Test {
        Set-LakeFront
        [void](Find-LakeNode '沿用桌面版' Button)
        [void](Find-LakeNode '沿用商店版' Button)
        Save-LakePage choice
        Invoke-SettingsFixture $root 'explicit'
        Invoke-SettingsFixture $root 'store-explicit'
        Invoke-LakeClick '沿用商店版' -Delay 700
        if($brokenStore){
            [void](Find-LakeNode '重新选择' Button)
            [void](Find-LakeNode 'DV-N06')
            Save-LakePage damaged
            Invoke-SettingsFixture $root 'explicit'
            Invoke-LakeClick '重新选择' -Delay 710
            Invoke-LakeClick '沿用桌面版' -Delay 740
        }
        Invoke-LakeClick '关闭设置'
        [void](Find-LakeNode '切换到夜间' Button)
        Save-LakePage carried
    }
    if($brokenStore){
        Invoke-SettingsFixture "$base\$name" 'migrated'
        Invoke-SettingsFixture "$base\$name" 'store-intact'
    }else{
        Invoke-SettingsFixture "$base\$name" 'store-migrated'
        Invoke-SettingsFixture "$base\$name" 'intact'
    }
}
