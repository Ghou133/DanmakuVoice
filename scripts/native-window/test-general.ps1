#requires -Version 7.0
# Positive clear uses only a brand new local-profile copy under this invocation.
# It has no startup integration. Direct mode exercises cancel and reopen only.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [ValidateSet('Direct','Offline')][string]$Mode='Direct')
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use a fresh test directory'}
$pass=@{Exe=$Exe;OutputDirectory=$OutputDirectory;Mode=$Mode;Visible=$true;Width=780;Height=580}
& "$PSScriptRoot\window.ps1" @pass -Test {
Set-LakeFront
$skip=Get-LakeNodes | Where-Object {$_.Current.Name -like '进入湖面*'} | Select-Object -First 1
if($skip){Invoke-LakeClick $skip.Current.Name}
Invoke-LakeClick '设置'
Invoke-LakeClick '通用' -Delay 800
Save-LakePage general
Invoke-LakeClick '关于'
Save-LakePage about
Send-LakeKey 27 450
Invoke-LakeClick '晨雾' RadioButton -Delay 1100
Save-LakePage day
Invoke-LakeClick 'English'
Save-LakePage en
Send-LakeKey 27 550
Save-LakePage back
Invoke-LakeClick 'General'
$r=[LakeWin]::Client($h)
Send-LakeWheel -2300 ($r.w-350) ($r.h-250)
Invoke-LakeClick 'Profile data'
Send-LakeWheel -1900 ($r.w-350) ($r.h-250)
Save-LakePage data
Invoke-LakeClick 'Clear current profile data'
Save-LakePage confirm
[void](Find-LakeNode 'Confirm permanent deletion' Button)
Send-LakeKey 27 500
Save-LakePage cancel
[void](Find-LakeNode 'English' Button)
[void](Find-LakeNode 'Clear current profile data' Button)
if((Get-LakeNodes |Where-Object {$_.Current.Name -eq 'Confirm permanent deletion'})){throw 'Clear review still open'}
}
& "$PSScriptRoot\window.ps1" @pass -Reopen -Test {
    Set-LakeFront
    python -c "import sqlite3,sys,pathlib
db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True)
assert db.execute('''SELECT json_extract(json,'$.language'),json_extract(json,'$.appearance') FROM settings WHERE key='desktop' ''').fetchone()==('en','light')
db.close()" $database
    if($LASTEXITCODE){throw 'Appearance or locale lost across cancellation and reopen'}
    Invoke-LakeClick 'Settings'
    Invoke-LakeClick 'General' -Delay 800
    [void](Find-LakeNode 'Mist' RadioButton)
    Save-LakePage reopened
    if($Mode -eq 'Offline') {
        if(!(Test-Path -LiteralPath "$root\lake-test.json") -or
            [IO.Path]::GetFullPath($database) -ne [IO.Path]::GetFullPath("$root\profile\DanmakuVoice-native-internal\danmakuvoice.sqlite3")) {
            throw 'Unknown offline test profile'
        }
        $r=[LakeWin]::Client($h)
        Send-LakeWheel -2400 ($r.w-350) ($r.h-250)
        Invoke-LakeClick 'Profile data'
        Send-LakeWheel -1900 ($r.w-350) ($r.h-250)
        Invoke-LakeClick 'Clear current profile data'
        Invoke-LakeClick 'Confirm permanent deletion' -Delay 1100
        Save-LakePage cleared
        python -c "import sqlite3,sys,pathlib
db=sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True)
assert not db.execute('''SELECT 1 FROM settings WHERE key='desktop' AND (json_extract(json,'$.language')='en' OR json_extract(json,'$.appearance')='light')''').fetchall()
db.close()" $database
        if($LASTEXITCODE){throw 'Cleared temporary profile still has test settings'}
    }
}
