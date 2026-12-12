#requires -Version 7.0
# Only health and capability checks against the two private loopback test peers.
# No synthesis, output devices or launching local service processes.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory)
$ErrorActionPreference='Stop'
if(!('VoiceReadinessPeer' -as [type])){
    Add-Type -TypeDefinition @"
using System;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
public sealed class VoiceReadinessPeer: IDisposable {
    readonly TcpListener listener = new TcpListener(IPAddress.Loopback,0);
    readonly CancellationTokenSource done = new CancellationTokenSource();
    readonly Task worker;
    public volatile bool Ready;
    public int Health, Capability, Unexpected;
    public int Port => ((IPEndPoint)listener.LocalEndpoint).Port;
    public VoiceReadinessPeer() {
        listener.Start();
        worker=Task.Run(Run);
    }
    async Task Run() {
        while(!done.IsCancellationRequested) {
            using var client=await listener.AcceptTcpClientAsync(done.Token);
            using var s=client.GetStream();
            using var r=new StreamReader(s,Encoding.ASCII);
            var line=await r.ReadLineAsync(done.Token);
            if(line==null)continue;
            while(!string.IsNullOrEmpty(await r.ReadLineAsync(done.Token))){}
            string body;
            if(line.StartsWith("GET /health ")) {
                Interlocked.Increment(ref Health);
                var v=Ready?"true":"false";
                body="{\"model_loaded\":"+v+",\"ready\":"+v+",\"stream_requests\":0}";
            } else if(line.StartsWith("GET /danmakuvoice/capabilities ")) {
                Interlocked.Increment(ref Capability);
                body="{\"protocol\":\"danmakuvoice-dots-paths-v1\",\"arbitrary_voice_paths\":true,\"reference_text_explicit\":true}";
            } else {
                Interlocked.Increment(ref Unexpected);
                body="{}";
            }
            var bytes=Encoding.ASCII.GetBytes("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: "+body.Length+"\r\nConnection: close\r\n\r\n"+body);
            await s.WriteAsync(bytes,done.Token);
        }
    }
    public void Dispose() {
        done.Cancel();
        listener.Stop();
        try {worker.GetAwaiter().GetResult();} catch(OperationCanceledException) {}
        done.Dispose();
    }
}
"@
}
$opts=@{Mode='Direct';Exe=$Exe;OutputDirectory=$OutputDirectory;Visible=$true;Width=780;Height=580}
& "$PSScriptRoot\window.ps1" @opts -Test {
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Save-LakePage empty
    Invoke-LakeClick '设置'
    Invoke-LakeClick '播报规则'
    Invoke-LakeClick '播报哪些消息'
    Invoke-LakeClick '免费礼物也读' CheckBox -Delay 680
    Invoke-LakeClick '免费礼物也读' CheckBox -Delay 680
}
$otherPeer=[VoiceReadinessPeer]::new()
$targetPeer=[VoiceReadinessPeer]::new()
$seed={
    if(!$Reopen -or $Mode -cne 'Direct' -or $database -cne "$root\app\DanmakuVoice-native-internal\danmakuvoice.sqlite3"){throw 'Not an isolated portable profile'}
    python -I -B -c "import pathlib,sqlite3,sys,json
with sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=rw',uri=True) as db:
    for table in ('connections','presets'):
        assert not db.execute('select count(*) from '+table).fetchone()[0]
    for i,port in enumerate(sys.argv[2:]):
        link='loop-'+str(i)
        k='voice-'+str(i)
        name=('映月','雨声')[i]
        settings=dict(provider='dots',endpoint='http://127.0.0.1:'+port,timeout_secs=5)
        db.execute('insert into connections(id,name,provider,settings_json) values(?,?,?,?)',(link,'fixture','dots',json.dumps(settings)))
        row=dict(id=k,name=name,connection_id=link,provider='dots',voice_id='fixture-'+k,speed=1.0,volume=0.7,sovits=None)
        db.execute('insert into presets(id,name,connection_id,provider,settings_json) values(?,?,?,?,?)',(k,name,link,'dots',json.dumps(row)))
    entry=db.execute('select json from settings where key=?',('rules',)).fetchone()
    assert entry
    rules=json.loads(entry[0])
    assert not rules['events']['free_gift_on']
    rules.update(default_preset_id='voice-0',preferred_presets={'dots':'voice-0'})
    db.execute('insert or replace into settings(key,json) values(?,?)', ('rules',json.dumps(rules)))
" $database $otherPeer.Port $targetPeer.Port
    if($LASTEXITCODE){throw 'Seeding failed'}
}
function Assert-OnlyDefault([string]$Id){
    python -I -B -c "import pathlib,sqlite3,sys,json
with sqlite3.connect(pathlib.Path(sys.argv[1]).as_uri()+'?mode=ro',uri=True) as db:
    rules=json.loads(db.execute('select json from settings where key=?',('rules',)).fetchone()[0])
    assert rules['default_preset_id']==rules['preferred_presets']['dots']==sys.argv[2]
    assert db.execute('select count(*) from presets').fetchone()[0]==2
" $database $Id
    if($LASTEXITCODE){throw "Default changed unexpectedly, expected $Id"}
    $info=@{expected=$Id;checks=$targetPeer.Health;capabilities=$targetPeer.Capability;other=$otherPeer.Health}
    Write-LakeTrace 'verify' $info
    if($otherPeer.Health -or $otherPeer.Capability -or $otherPeer.Unexpected -or $targetPeer.Unexpected){throw 'Unexpected service operation'}
}
try {
    & "$PSScriptRoot\window.ps1" @opts -Reopen -Prepare $seed -Test {
        Set-LakeFront
        Invoke-LakeClick '映月'
        Save-LakePage choices
        Invoke-LakeClick '雨声'
        Save-LakePage recover
        Assert-OnlyDefault 'voice-0'
        Invoke-LakeClick '返回声音列表'
        Assert-OnlyDefault 'voice-0'
        Invoke-LakeClick '雨声'
        Write-LakeTrace 'before-escape' (Get-LakeState)
        Set-LakeFront
        Send-LakeKey 27 450
        [void](Find-LakeNode '管理声音' 'Button')
        Save-LakePage escaped
        Assert-OnlyDefault 'voice-0'
        if($targetPeer.Health){throw 'Service contacted before the explicit check'}
        Invoke-LakeClick '雨声'
        Invoke-LakeClick '检查服务' -Delay 940
        Save-LakePage rejected
        Assert-OnlyDefault 'voice-0'
        if($targetPeer.Health -ne 1 -or $targetPeer.Capability -ne 1){throw 'Missing target health or capability check'}
        $targetPeer.Ready=$true
        Invoke-LakeClick '重新检查' -Delay 1000
        Save-LakePage selected
        Assert-OnlyDefault 'voice-1'
        if($targetPeer.Health -ne 2 -or $targetPeer.Capability -ne 2){throw 'Incorrect readiness or capability count'}
        Set-LakeFront
        Send-LakeKey 27 660
        Save-LakePage dock
        [void](Find-LakeNode '雨声' Button)
    }
    & "$PSScriptRoot\window.ps1" @opts -Reopen -Test {
        Set-LakeFront
        Save-LakePage reopened
        [void](Find-LakeNode '雨声' Button)
        Assert-OnlyDefault 'voice-1'
    }
}finally{
    $targetPeer.Dispose()
    $otherPeer.Dispose()
}
