# This opaque, borderless test window belongs to this harness. No desktop
# screenshots or inspection of other programs. A dedicated thread pumps it.
if (!('LakePeer' -as [type])){
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Threading;

public sealed class LakePeer : IDisposable {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr CreateWindowExW(uint ex,string cls,string title,uint style,int x,int y,int w,int h,IntPtr owner,IntPtr menu,IntPtr instance,IntPtr param);
    [DllImport("user32.dll")] static extern bool PostThreadMessageW(uint id,uint msg,IntPtr w,IntPtr l);
    [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr h);
    [DllImport("user32.dll")] static extern int GetMessageW(IntPtr message,IntPtr hwnd,uint min,uint max);
    [DllImport("user32.dll")] static extern IntPtr DispatchMessageW(IntPtr msg);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out int pid);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool BringWindowToTop(IntPtr h);
    [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a,uint b,bool join);
    const uint Activate=0x8000+207;
    readonly object sourceLock=new object();
    IntPtr sourceWindow;
    int sourceProcess;
    readonly Thread thread;
    readonly ManualResetEventSlim ready=new ManualResetEventSlim(false);
    uint tid;
    public IntPtr Handle { get; private set; }
    bool returnToLake;
    public bool FromLake(IntPtr lake,int process) => Transfer(lake,process,false);
    public bool ToLake(IntPtr lake,int process) => Transfer(lake,process,true);
    bool Transfer(IntPtr lake,int process,bool returning) {
        if(GetForegroundWindow()!=(returning ? Handle : lake))return false;
        lock(sourceLock){
            sourceWindow=lake;
            sourceProcess=process;
            returnToLake=returning;
        }
        return PostThreadMessageW(tid,Activate,IntPtr.Zero,IntPtr.Zero);
    }
    void TransferForeground(IntPtr lake,int process,bool returning) {
        // Only the two isolated test windows may participate. Stop if a
        // different application came to the foreground between phases.
        IntPtr source=returning ? Handle : lake;
        IntPtr target=returning ? lake : Handle;
        if(GetForegroundWindow()!=source)return;
        uint previous=GetWindowThreadProcessId(lake,out int owner);
        uint caller=GetCurrentThreadId();
        if(owner!=process || previous==0 || previous==caller) return;
        bool connected=AttachThreadInput(caller,previous,true);
        try {
            if(GetForegroundWindow()==source){
                BringWindowToTop(target);
                SetForegroundWindow(target);
            }
        }
        finally { if(connected) AttachThreadInput(caller,previous,false); }
    }
    public LakePeer(){
        thread=new Thread(Run){IsBackground=true,Name="DanmakuVoice foreground peer"};
        thread.Start();
        if(!ready.Wait(4000) || Handle==IntPtr.Zero) throw new Exception("Test peer did not start");
    }
    void Run(){
        SetThreadDpiAwarenessContext((IntPtr)(-4));
        tid=GetCurrentThreadId();
        // SS_BLACKRECT, WS_POPUP, WS_EX_TOOLWINDOW. No rounded border.
        Handle=CreateWindowExW(0x80,"STATIC","DanmakuVoice · Local foreground peer",0x80000004,0,0,160,90,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero);
        ready.Set();
        var msg=Marshal.AllocHGlobal(128);
        try {
            while(GetMessageW(msg,IntPtr.Zero,0,0)>0) {
                if(Marshal.ReadIntPtr(msg)==IntPtr.Zero && Marshal.ReadInt32(msg,IntPtr.Size)==Activate) {
                    IntPtr lake;
                    int owner;
                    bool returning;
                    lock(sourceLock){
                        lake=sourceWindow;
                        owner=sourceProcess;
                        returning=returnToLake;
                        sourceWindow=IntPtr.Zero;
                    }
                    if(lake!=IntPtr.Zero) TransferForeground(lake,owner,returning);
                } else DispatchMessageW(msg);
            }
        }
        finally { Marshal.FreeHGlobal(msg);DestroyWindow(Handle); }
    }
    public void Dispose(){
        PostThreadMessageW(tid,18,IntPtr.Zero,IntPtr.Zero);
        if (!thread.Join(3000)) throw new Exception("Test peer did not exit");
        ready.Dispose();
    }
}
"@
}

function Show-ResidentPeer([bool]$Cover){
    if([LakeWin]::Owner($peer.Handle) -ne $PID){throw 'Unknown test peer'}
    $frame=[LakeWin]::Client($h)
    if([LakeWin]::GetForegroundWindow() -ne $h){throw 'The lake must be in front before transferring to its test peer'}
    if($Cover){
        $x=$frame.x-8; $y=$frame.y-8; $w=$frame.w+16; $heightPx=$frame.h+16
    }else{
        $x=$frame.x+$frame.w+20; $y=$frame.y; $w=192; $heightPx=108
        if($x+$w -gt [LakeWin]::GetSystemMetrics(0)){throw 'No space for the test peer next to the lake'}
    }
    if(![LakeWin]::SetWindowPos($peer.Handle,0,$x,$y,$w,$heightPx,0x40)){throw 'Peer placement failed'}
    [void][LakeWin]::SetForegroundWindow($peer.Handle)
    Start-Sleep -Milliseconds 200
    if([LakeWin]::GetForegroundWindow() -ne $peer.Handle){
        Assert-LakeHandle $h
        $transferred=$peer.FromLake($h,$p.Id)
        Write-LakeTrace 'peer-retry' @{cover=$Cover;sent=$transferred;main=Get-LakeState}
        Start-Sleep -Milliseconds 100
    }
    if([LakeWin]::GetForegroundWindow() -ne $peer.Handle){
        try{[Windows.Automation.AutomationElement]::FromHandle($peer.Handle).SetFocus()}catch{}
        Start-Sleep -Milliseconds 125
    }
    $b=[LakeWin]::Client($peer.Handle)
    $ok=if($Cover){$b.x -le $frame.x -and $b.y -le $frame.y -and ($b.x+$b.w) -ge ($frame.x+$frame.w) -and ($b.y+$b.h) -ge ($frame.y+$frame.h)}else{$b.x -ge ($frame.x+$frame.w)}
    $front=[LakeWin]::GetForegroundWindow() -eq $peer.Handle
    Write-LakeTrace 'peer' @{hwnd=$peer.Handle.ToInt64();bounds=@($b.x,$b.y,$b.w,$b.h);cover=$Cover;geometry=$ok;front=$front;main=(Get-LakeState)}
    if(!$ok -or !$front){throw 'Foreground or coverage mismatch'}
}

function Hide-ResidentPeer {
    if([LakeWin]::Owner($peer.Handle) -ne $PID){throw 'Unknown test peer'}
    # SW_HIDE alone can leave the now-hidden test HWND in the foreground.
    # Hand control back while this process still owns the foreground. Only
    # address the verified app HWND, never another program or its input queue.
    Assert-LakeHandle $h
    if([LakeWin]::GetForegroundWindow() -eq $peer.Handle){
        $sent=$peer.ToLake($h,$p.Id)
        $until=[Diagnostics.Stopwatch]::StartNew()
        while([LakeWin]::GetForegroundWindow() -ne $h -and $until.ElapsedMilliseconds -lt 120){
            Start-Sleep -Milliseconds 5
        }
        $current=[LakeWin]::GetForegroundWindow()
        Write-LakeTrace 'peer-return' @{sent=$sent;main=$current -eq $h;peer=$current -eq $peer.Handle;ms=$until.ElapsedMilliseconds}
        if($current -ne $h){throw 'Test peer did not return foreground to the app'}
    }
    [void][LakeWin]::ShowWindow($peer.Handle,0)
}
