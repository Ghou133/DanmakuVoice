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
store=action.startswith('store-')
action=action.removeprefix('store-')
where=root/'local'
if store:
    where=where/'Packages'/'CurePirsm.334999D231AD4_srm51y1gxbpqm'/'LocalCache'/'Local'
old=where/'DanmakuVoice'
marker=root/('store.sha' if store else 'old.sha')
volume=0.625 if store else 0.375
new=root/'app'/'DanmakuVoice-native-internal'
db='danmakuvoice.sqlite3'
p=old/db
def fingerprint():
    return json.dumps({x.name:[x.stat().st_mtime_ns,hashlib.sha256(x.read_bytes()).hexdigest()]
                       for x in old.iterdir()},sort_keys=True)
if action in ('install','invalid','wal','bare-wal'):
    old.mkdir(parents=True)
    with_wal=action in ('wal','bare-wal')
    source=(root/('store-writer' if store else 'desktop-writer')) if with_wal else p
    c=sqlite3.connect(source)
    c.execute('PRAGMA page_size=4096')
    c.executescript('''
     CREATE TABLE settings(key TEXT PRIMARY KEY,json TEXT NOT NULL);
     CREATE TABLE assets(id TEXT PRIMARY KEY,name TEXT NOT NULL,relative_path TEXT NOT NULL UNIQUE,
                         sha256 TEXT NOT NULL,bytes INTEGER NOT NULL CHECK(bytes>=0));
     CREATE TABLE connections(id TEXT PRIMARY KEY,name TEXT NOT NULL,provider TEXT NOT NULL,
                              settings_json TEXT NOT NULL,protected_credential BLOB);
     CREATE TABLE presets(id TEXT PRIMARY KEY,name TEXT NOT NULL,connection_id TEXT NOT NULL,
                          provider TEXT NOT NULL,settings_json TEXT NOT NULL,
                          FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE RESTRICT);
     CREATE TABLE bindings(id TEXT PRIMARY KEY,platform TEXT NOT NULL,user_id TEXT,legacy_user_name TEXT,
                           preset_id TEXT NOT NULL,enabled INTEGER NOT NULL CHECK(enabled IN (0,1)),user_name TEXT,
                           FOREIGN KEY(preset_id) REFERENCES presets(id) ON DELETE RESTRICT);
     CREATE TABLE protected_secrets(key TEXT PRIMARY KEY,protected_value BLOB NOT NULL);
     CREATE TABLE reference_profiles(connection_id TEXT NOT NULL,role_key TEXT NOT NULL,provider TEXT NOT NULL,
                                    profile_json TEXT NOT NULL,PRIMARY KEY(connection_id,role_key),
                                    FOREIGN KEY(connection_id) REFERENCES connections(id) ON DELETE CASCADE);
     CREATE UNIQUE INDEX bindings_exact_name ON bindings(platform,user_name) WHERE user_id IS NULL AND user_name IS NOT NULL;
     INSERT INTO protected_secrets VALUES('fixture-only',x'0123');
    ''')
    connection=dict(provider='dots',endpoint='http://127.0.0.1:1',timeout_secs=30)
    preset=dict(id='moon',name='月色',connection_id='local',provider='dots',voice_id='test-voice',speed=1.25,volume=0.75)
    c.execute("INSERT INTO connections VALUES('local','合成连接','dots',?,x'01234567')",(json.dumps(connection),))
    c.execute("INSERT INTO presets VALUES('moon','月色','local','dots',?)",(json.dumps(preset),))
    c.execute("INSERT INTO bindings VALUES('fixture','bilibili',NULL,NULL,'moon',1,'合成观众')")
    data=dict(desktop=dict(onboarding_done=True,appearance='light',master_volume=volume,broadcaster_uid=12,authenticated=True),
      live=dict(room_id=77),overlay=dict(enabled=True,names='none',title='月光小站',token='e'*32),obs=dict(enabled=True,port=4678))
    # Leave the wrong values in the DB. The two settings can only come from WAL.
    if with_wal:
        data['desktop']['master_volume']=0.125
        data['live']['room_id']=66
    c.executemany('INSERT INTO settings VALUES(?,?)',[(k,json.dumps(v)) for k,v in data.items()])
    c.execute('PRAGMA user_version='+('99' if action=='invalid' else '6'))
    c.commit()
    if with_wal:
        assert c.execute('PRAGMA journal_mode=WAL').fetchone()[0]=='wal'
        c.execute('PRAGMA wal_autocheckpoint=0')
        c.execute('PRAGMA synchronous=OFF') # Synthetic scratch writer only.
        for i in range(902):
            data['desktop']['master_volume']=volume if i%2 else 0.25
            c.execute("UPDATE settings SET json=? WHERE key='desktop'",(json.dumps(data['desktop']),))
            c.commit()
        c.execute("UPDATE settings SET json=? WHERE key='live'",(json.dumps(dict(room_id=77)),))
        c.commit()
        for suffix in ('','-wal','-shm'):
            if action=='bare-wal' and suffix=='-shm':
                continue
            (old/(db+suffix)).write_bytes(Path(str(source)+suffix).read_bytes())
        assert p.stat().st_size==69632
        assert (old/(db+'-wal')).stat().st_size==3720392
        if action=='wal':
            assert (old/(db+'-shm')).stat().st_size==32768
        main=sqlite3.connect(p.as_uri()+'?mode=ro&immutable=1',uri=True)
        saved={k:json.loads(v) for k,v in main.execute('SELECT key,json FROM settings')}
        assert saved['desktop']['master_volume']==0.125 and saved['live']['room_id']==66
        main.close()
    c.close()
    marker.write_text(fingerprint())
else:
    assert marker.read_text()==fingerprint()
    if action=='intact':
        pass
    elif action=='repair':
        assert not (new/db).exists()
        c=sqlite3.connect(p)
        c.execute('PRAGMA user_version=6')
        c.close()
        marker.write_text(fingerprint())
    elif action=='explicit':
        assert not (new/db).exists()
    else:
        assert (new/db).is_file()
        c=sqlite3.connect((new/db).as_uri()+'?mode=ro&immutable=1',uri=True)
        rows={k:json.loads(v) for k,v in c.execute("SELECT key,json FROM settings WHERE key IN ('desktop','live','obs','overlay')")}
        assert not c.execute("SELECT 1 FROM protected_secrets WHERE key='fixture-only'").fetchone()
        assert not c.execute("SELECT 1 FROM connections WHERE protected_credential IS NOT NULL").fetchone()
        if action=='fresh':
            assert rows.get('desktop',{}).get('master_volume',1)==1
            assert rows.get('live',{}).get('room_id')!=77
            assert not c.execute("SELECT 1 FROM presets WHERE id='moon'").fetchone()
        else:
            assert rows['desktop']['master_volume']==volume and not rows['desktop'].get('broadcaster_uid')
            assert rows['live']['room_id']==77 and not rows['desktop'].get('authenticated')
            assert c.execute("SELECT name FROM connections WHERE id='local'").fetchone()==('合成连接',)
            assert json.loads(c.execute("SELECT settings_json FROM presets WHERE id='moon'").fetchone()[0])['speed']==1.25
            assert c.execute("SELECT preset_id FROM bindings WHERE user_name='合成观众' AND enabled=1").fetchone()==('moon',)
            assert rows['overlay']['names']==('all' if action=='edited' else 'none')
            assert rows['overlay']['title']=='月光小站' and not rows['overlay']['enabled'] and rows['overlay']['token']!='e'*32
            assert rows['obs']['port']==4678 and not rows['obs']['enabled']
        c.close()
"@ | python -X utf8 -B - "$folderPath" $Action
    if($LASTEXITCODE){throw "SQLite fixture failed at $Action"}
}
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
