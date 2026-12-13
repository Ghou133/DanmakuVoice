# The caller owns $base. Only seed a fresh window.ps1 sandbox immediately
# below it. Never resolve a user profile from the current environment.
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
room=action.startswith('room-')
action=action.removeprefix('room-')
room_id=87654321 if room else 77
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
    if room:
        connection=dict(provider='doubao',timeout_secs=30)
        preset.update(name='湖畔晚风（合成版）',provider='doubao')
    c.execute("INSERT INTO connections VALUES('local','合成连接',?,?,x'01234567')",(connection['provider'],json.dumps(connection)))
    c.execute("INSERT INTO presets VALUES('moon',?,'local',?,?)",(preset['name'],preset['provider'],json.dumps(preset)))
    c.execute("INSERT INTO bindings VALUES('fixture','bilibili',NULL,NULL,'moon',1,'合成观众')")
    data=dict(desktop=dict(onboarding_done=True,appearance='light',master_volume=volume,broadcaster_uid=12,authenticated=True),
      live=dict(room_id=room_id),overlay=dict(enabled=True,names='none',title='月光小站',token='e'*32),obs=dict(enabled=True,port=4678))
    if room:
        for i in range(2,11):
            c.execute("INSERT INTO bindings VALUES(?,'bilibili',NULL,NULL,'moon',1,?)",(f'guest{i}',f'合成访客{i}'))
        data['desktop']['appearance']='dark'
        data['overlay']['names']='special'
        data['rules']=dict(
            events=dict(danmaku_on=True,gift_on=True,free_gift_on=False,super_chat_on=True,
                        guard_on=True,gift_threshold_yuan=5.0,super_chat_threshold_yuan=30.0),
            templates=dict(danmaku='{user_name}说{message}',gift='{user_name}赠送{gift_name}',
                           super_chat='{user_name}说{message}',guard='{user_name}开通{guard_name}'),
            user_words=[],message_words=[],sounds=[],default_preset_id='moon')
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
        c.execute("UPDATE settings SET json=? WHERE key='live'",(json.dumps(dict(room_id=room_id)),))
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
            assert rows['live']['room_id']==room_id and not rows['desktop'].get('authenticated')
            assert c.execute("SELECT name FROM connections WHERE id='local'").fetchone()==('合成连接',)
            assert json.loads(c.execute("SELECT settings_json FROM presets WHERE id='moon'").fetchone()[0])['speed']==1.25
            assert c.execute("SELECT preset_id FROM bindings WHERE user_name='合成观众' AND enabled=1").fetchone()==('moon',)
            assert rows['overlay']['names']==('special' if room else 'all' if action=='edited' else 'none')
            assert rows['overlay']['title']=='月光小站' and not rows['overlay']['enabled'] and rows['overlay']['token']!='e'*32
            if room:
                assert rows['desktop']['appearance']=='dark' and c.execute('SELECT COUNT(*) FROM bindings').fetchone()==(10,)
                assert json.loads(c.execute("SELECT json FROM settings WHERE key='rules'").fetchone()[0])['default_preset_id']=='moon'
            assert rows['obs']['port']==4678 and not rows['obs']['enabled']
        c.close()
"@ | python -X utf8 -B - "$folderPath" $Action
    if($LASTEXITCODE){throw "SQLite fixture failed at $Action"}
}
