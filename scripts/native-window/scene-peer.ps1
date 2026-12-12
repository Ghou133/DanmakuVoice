#requires -Version 7.4
# Synthetic scene on a private ephemeral port. No OBS process, browser server
# or auth. Reject every command outside the prescribed placement flow.
if(!('LakeScenePeer' -as [type])){
Add-Type -TypeDefinition @"
using System;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using System.Collections.Concurrent;

public sealed class LakeScenePeer: IDisposable {
    readonly TcpListener listener = new TcpListener(IPAddress.Loopback,0);
    readonly CancellationTokenSource done = new CancellationTokenSource();
    readonly Task worker;
    public volatile bool Enabled, Conflict, DisableWgc;
    public volatile string Settings;
    public int Sessions, Creates, Shows;
    public ConcurrentQueue<string> Requests = new ConcurrentQueue<string>();
    public int Port => ((IPEndPoint)listener.LocalEndpoint).Port;
    const string Title="DanmakuVoice · Overlay";
    public LakeScenePeer(){
        listener.Start();
        worker=Task.Run(Run);
    }
    async Task Run(){
        while(!done.IsCancellationRequested) {
            using var client=await listener.AcceptTcpClientAsync(done.Token);
            using var stream=client.GetStream();
            using var r=new StreamReader(stream,Encoding.ASCII,false,1024,true);
            string key=null;
            for(int i=0;i<32;i++){
                var s=await r.ReadLineAsync(done.Token);
                if(String.IsNullOrEmpty(s))break;
                if(s.StartsWith("Sec-WebSocket-Key:",StringComparison.OrdinalIgnoreCase))
                    key=s.Substring(s.IndexOf(':')+1).Trim();
            }
            if(key==null) throw new Exception("No WebSocket handshake");
            var hash=SHA1.HashData(Encoding.ASCII.GetBytes(key+"258EAFA5-E914-47DA-95CA-C5AB0DC85B11"));
            var response="HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: "+Convert.ToBase64String(hash)+"\r\n\r\n";
            await stream.WriteAsync(Encoding.ASCII.GetBytes(response),done.Token);
            using var ws=WebSocket.CreateFromStream(stream,true,null,TimeSpan.FromSeconds(15));
            Task Send(object x)=>ws.SendAsync(new ArraySegment<byte>(JsonSerializer.SerializeToUtf8Bytes(x)),WebSocketMessageType.Text,true,done.Token);
            await Send(new {op=0,d=new {rpcVersion=1}});
            Interlocked.Increment(ref Sessions);
            var buffer=new byte[16384];
            while(!done.IsCancellationRequested){
                var msg=await ws.ReceiveAsync(new ArraySegment<byte>(buffer),done.Token);
                if(msg.MessageType==WebSocketMessageType.Close)break;
                if(msg.MessageType!=WebSocketMessageType.Text||!msg.EndOfMessage)throw new Exception("Unexpected test request");
                using var doc=JsonDocument.Parse(new ReadOnlyMemory<byte>(buffer,0,msg.Count));
                var data=doc.RootElement.GetProperty("d");
                if(doc.RootElement.GetProperty("op").GetInt32()==1){
                    await Send(new {op=2,d=new {rpcVersion=1}});
                    continue;
                }
                string op=data.GetProperty("requestType").GetString();
                string id=data.GetProperty("requestId").GetString();
                Requests.Enqueue(op);
                data.TryGetProperty("requestData",out var args);
                int code=100;
                object result=null;
                switch(op){
                    case "GetVersion":result=new {obsVersion="synthetic",obsWebSocketVersion="5"};break;
                    case "GetStreamStatus":result=new {outputActive=false};break;
                    case "GetVideoSettings":result=new {baseWidth=1280, baseHeight=720};break;
                    case "GetCurrentProgramScene":result=new {currentProgramSceneName="月下"};break;
                    case "GetInputSettings":
                        if(args.GetProperty("inputName").GetString()!=Title)throw new Exception("Unknown input");
                        if(Settings==null)code=600;
                        else result=new {inputKind="window_capture",inputSettings=JsonSerializer.Deserialize<JsonElement>(Settings)};
                        break;
                    case "GetSceneItemList":
                        if(args.GetProperty("sceneName").GetString()!="月下")throw new Exception("Wrong scene");
                        var items=new System.Collections.Generic.List<object>();
                        if(Settings!=null)items.Add(new {sourceName=Title,inputKind="window_capture",sceneItemId=77,sceneItemEnabled=Enabled});
                        if(Conflict)items.Add(new {sourceName="弹幕姬叠加层",inputKind="browser_source",sceneItemId=44,sceneItemEnabled=true});
                        result=new {sceneItems=items};
                        break;
                    case "GetInputPropertiesListPropertyItems":
                        if(args.GetProperty("propertyName").GetString()!="method")throw new Exception("Wrong property");
                        result=new {propertyItems=new[]{new {itemValue=2,itemEnabled=!DisableWgc}}};
                        break;
                    case "CreateInput":
                        if(Settings!=null || args.GetProperty("sceneName").GetString()!="月下" ||
                           args.GetProperty("inputName").GetString()!=Title ||
                           args.GetProperty("inputKind").GetString()!="window_capture" ||
                           args.GetProperty("sceneItemEnabled").GetBoolean())throw new Exception("Unexpected input creation");
                        Settings=args.GetProperty("inputSettings").GetRawText();
                        Interlocked.Increment(ref Creates);
                        result=new {sceneItemId=77};
                        break;
                    case "SetSceneItemEnabled":
                        if(Enabled || DisableWgc || Conflict || args.GetProperty("sceneName").GetString()!="月下" ||
                            args.GetProperty("sceneItemId").GetInt32()!=77 || !args.GetProperty("sceneItemEnabled").GetBoolean())
                            throw new Exception("Unexpected visibility change");
                        Enabled=true;
                        Interlocked.Increment(ref Shows);
                        break;
                    default:throw new Exception("Unexpected OBS request "+op);
                }
                await Send(new {op=7,d=new {requestType=op,requestId=id,requestStatus=new {code,result=code==100},responseData=result}});
            }
        }
    }
    public void Check(){
        if(worker.IsCompleted)worker.GetAwaiter().GetResult();
    }
    public void Dispose() {
        done.Cancel();
        try {worker.GetAwaiter().GetResult();} catch(OperationCanceledException) {}
        finally {listener.Stop();done.Dispose();}
    }
}
"@
}
