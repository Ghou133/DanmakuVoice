#requires -Version 7.0
# The launcher's LOCALAPPDATA points at each fresh sandbox. Use a synthetic
# v6 legacy store there, never ask Windows for the caller's profile.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
if(Test-Path -LiteralPath $OutputDirectory){throw 'Use a new migration test directory'}
$base=(New-Item -ItemType Directory -Path $OutputDirectory).FullName
$window="$PSScriptRoot\window.ps1"
function Invoke-SettingsFixture([string]$Folder,[string]$Action){
    $folderPath=[IO.Path]::GetFullPath($Folder)
    if([IO.Path]::GetDirectoryName($folderPath) -ne $base -or !(Test-Path -LiteralPath "$folderPath\lake-test.json")){throw 'Not the expected test copy'}
    @"
import sys,sqlite3,json,hashlib
from pathlib import Path
root=Path(sys.argv[1])
action=sys.argv[2]
old=root/'local'/'DanmakuVoice'
new=root/'app'/'DanmakuVoice-native-internal'
db='danmakuvoice.sqlite3'
p=old/db
if action in ('install','invalid'):
    old.mkdir()
    c=sqlite3.connect(p)
    c.executescript('''
     CREATE TABLE settings(key TEXT PRIMARY KEY, json TEXT NOT NULL);
     CREATE TABLE connections(id TEXT PRIMARY KEY,name TEXT,provider TEXT,settings_json TEXT,protected_credential BLOB);
     CREATE TABLE presets(id TEXT PRIMARY KEY,name TEXT,connection_id TEXT,provider TEXT,settings_json TEXT);
     CREATE TABLE bindings(id TEXT PRIMARY KEY,platform TEXT,user_id TEXT,legacy_user_name TEXT,preset_id TEXT,enabled INTEGER,user_name TEXT);
     CREATE TABLE assets(id TEXT PRIMARY KEY,name TEXT,relative_path TEXT,sha256 TEXT,bytes INTEGER);
     CREATE TABLE protected_secrets(key TEXT PRIMARY KEY,protected_value BLOB);
     CREATE TABLE reference_profiles(connection_id TEXT,role_key TEXT,provider TEXT,profile_json TEXT);
     INSERT INTO protected_secrets VALUES('fixture-only',x'0123');
    ''')
    data=dict(desktop=dict(onboarding_done=True,appearance='light',master_volume=0.375,broadcaster_uid=12,authenticated=True),
      live=dict(room_id=77),overlay=dict(enabled=True,names='none',title='月光小站',token='e'*32),obs=dict(enabled=True,port=4678))
    c.executemany('INSERT INTO settings VALUES(?,?)',[(k,json.dumps(v)) for k,v in data.items()])
    c.execute('PRAGMA user_version='+('6' if action=='install' else '99'))
    c.commit()
    c.close()
    (root/'old.sha').write_text(hashlib.sha256(p.read_bytes()).hexdigest())
else:
    assert (root/'old.sha').read_text()==hashlib.sha256(p.read_bytes()).hexdigest()
    assert list(old.iterdir())==[p]
    if action=='repair':
        assert not (new/db).exists()
        c=sqlite3.connect(p)
        c.execute('PRAGMA user_version=6')
        c.close()
        (root/'old.sha').write_text(hashlib.sha256(p.read_bytes()).hexdigest())
    elif action=='explicit':
        assert not (new/db).exists()
    else:
        assert (new/db).is_file()
        c=sqlite3.connect((new/db).as_uri()+'?mode=ro&immutable=1',uri=True)
        rows={k:json.loads(v) for k,v in c.execute("SELECT key,json FROM settings WHERE key IN ('desktop','live','obs','overlay')")}
        assert not c.execute("SELECT 1 FROM protected_secrets WHERE key='fixture-only'").fetchone()
        if action=='fresh':
            assert rows.get('desktop',{}).get('master_volume',1)==1
            assert rows.get('live',{}).get('room_id')!=77
        else:
            assert rows['desktop']['master_volume']==0.375 and not rows['desktop'].get('broadcaster_uid')
            assert rows['live']['room_id']==77
            assert rows['overlay']['names']==('all' if action=='edited' else 'none')
            assert rows['overlay']['title']=='月光小站' and not rows['overlay']['enabled'] and rows['overlay']['token']!='e'*32
            assert rows['obs']['port']==4678 and not rows['obs']['enabled']
        c.close()
"@ | python -X utf8 -B - "$folderPath" $Action
    if($LASTEXITCODE){throw "SQLite fixture failed at $Action"}
}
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
    Save-LakePage incompatible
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
