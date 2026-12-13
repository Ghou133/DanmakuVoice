#requires -Version 7.0
# Drive only the new private copy created here. No global keyboard/mouse input,
# desktop screenshots, clipboard or installed copy. Run via pwsh -NoProfile.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [Parameter(Mandatory)][scriptblock]$Test,
    [ValidateSet('Account','Offline','Direct','Legacy','Temporary','Bench')][string]$Mode='Account',
    [int]$Width=1040, [int]$Height=740,
    [switch]$Visible, [switch]$Reopen,
    [scriptblock]$Prepare, [switch]$NoUIA
)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Windows.Forms,UIAutomationClient,UIAutomationTypes
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Collections.Generic;
public static class LakeWin {
    public delegate bool EnumFn(IntPtr h, IntPtr unused);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumFn cb, IntPtr lp);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder title,int count);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder title,int count);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h,int cmd);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h,uint msg,IntPtr w,IntPtr l);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x,int y,int width,int height,uint flags);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int which);
    [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint k,uint mode);
    [DllImport("user32.dll")] public static extern IntPtr GetKeyboardLayout(uint thread);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr awareness);
    [DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr hwnd, int index);
    [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint what);
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h,uint what);
    [DllImport("user32.dll")] public static extern IntPtr GetLastActivePopup(IntPtr h);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr h,uint attr,out int value,int size);
    public static int Cloaked(IntPtr h) {
        if (DwmGetWindowAttribute(h,14,out int value,4)<0) throw new Exception("Cloak state unavailable");
        return value;
    }
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd,IntPtr dc,uint flags);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Box r);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Location l);
    [StructLayout(LayoutKind.Sequential)] public struct Box {public int x,y,w,h;}
    [StructLayout(LayoutKind.Sequential)] public struct Location {public int x,y;}
    [DllImport("user32.dll")] public static extern int GetKeyboardLayoutList(int n, [Out] IntPtr[] layouts);
    [DllImport("imm32.dll")] public static extern IntPtr ImmGetDefaultIMEWnd(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m,IntPtr w,IntPtr l);
    public static void Wheel(IntPtr h,int xy,int delta,int screen) {
        PostMessageW(h,0x200,0,xy+1);
        PostMessageW(h,0x200,0,xy);
        PostMessageW(h,0x20a,delta << 16,screen);
    }
    public static void Click(IntPtr h, int xy) {
        if(!PostMessageW(h,0x200,0,xy+1) || !PostMessageW(h,0x200,0,xy) || !PostMessageW(h,0x201,1,xy))throw new Exception("pointer press failed");

        if(!PostMessageW(h,0x200,1,xy+1) || !PostMessageW(h,0x200,1,xy) || !PostMessageW(h,0x202,0,xy))throw new Exception("pointer release failed");
    }
    public static void ClickThenLeave(IntPtr h, int xy, int over) {
        Click(h,xy);
        // WM_MOUSEMOVE over another control, then WM_MOUSELEAVE, without
        // a second press or a system cursor move.
        if(!PostMessageW(h,0x200,0,over) || !PostMessageW(h,0x2a3,0,0))throw new Exception("pointer leave failed");
    }
    public static int Owner(IntPtr h) { GetWindowThreadProcessId(h,out var pid); return (int)pid; }
    public static uint ThreadId(IntPtr h) {return GetWindowThreadProcessId(h,out _);}
    public static Box Client(IntPtr h) {
        if(!GetClientRect(h,out var r))throw new Exception("No test window");
        var l=new Location();
        if(!ClientToScreen(h,ref l))throw new Exception("No client origin");
        r.x=l.x; r.y=l.y; return r;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct GuiState {
        public uint size, flags;
        public IntPtr active, focus, capture, menuOwner, moveSize, caret;
        public int left, top, right, bottom;
    }
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref GuiState gui);
    public static bool[] FocusState(IntPtr h) {
        var thread=ThreadId(h);
        var gui = new GuiState { size=(uint)Marshal.SizeOf<GuiState>() };
        if(thread==0 || !GetGUIThreadInfo(thread, ref gui))
            throw new Exception("Cannot read the test window focus state");
        return new bool[] { gui.active==h, gui.focus==h, gui.focus==IntPtr.Zero };
    }
    public static IntPtr[] Windows(int pid) {
        var result = new List<IntPtr>();
        EnumWindows((h,lp)=>{ if(Owner(h)==pid) result.Add(h); return true; },IntPtr.Zero);
        return result.ToArray();
    }
    public static string Title(IntPtr h) { var s=new StringBuilder(128);GetWindowText(h,s,128);return s.ToString(); }
    public static string Class(IntPtr h) { var s=new StringBuilder(128);GetClassName(h,s,128);return s.ToString(); }
}
"@
$previousDpi=[LakeWin]::SetThreadDpiAwarenessContext(-4)
$root=[IO.Path]::GetFullPath($OutputDirectory)
if (!$Reopen) {
    if(Test-Path -LiteralPath $root){throw 'Use a new test output directory'}
    foreach ($name in '','app','local','temp','roaming','web','profile'){
        [void][IO.Directory]::CreateDirectory((Join-Path $root $name))
    }
    $bin=Join-Path $root ('app\'+[IO.Path]::GetFileName($Exe))
    Copy-Item -LiteralPath $Exe -Destination $bin
    $dll=Join-Path (Split-Path -Parent $Exe) 'danmakuvoice_doubao_auth_window.dll'
    if(Test-Path -LiteralPath $dll){Copy-Item -LiteralPath $dll -Destination "$root\app"}
    [ordered]@{mode=$Mode; file=$bin; sha256=(Get-FileHash -LiteralPath $bin).Hash;created=[datetime]::UtcNow} | ConvertTo-Json | Set-Content "$root\lake-test.json"
} else {
    $proof=Get-Content -Raw -LiteralPath "$root\lake-test.json" | ConvertFrom-Json
    $bin=Join-Path $root ('app\'+[IO.Path]::GetFileName($Exe))
    if($proof.mode -ne $Mode -or $proof.file -ne $bin -or $proof.sha256 -ne (Get-FileHash -LiteralPath $bin).Hash -or $proof.sha256 -ne (Get-FileHash -LiteralPath $Exe).Hash){throw 'Test copy mismatch'}
}
$run=Join-Path $root ('run-'+(Get-Date -Format 'yyyyMMdd-HHmmss-fff'))
[void](New-Item -ItemType Directory -Path $run)
$profileRoot=if($Mode -eq 'Direct'){"$root\app"}elseif($Mode -eq 'Bench'){"$run\resident"}else{"$root\profile"}
$database=if($Mode -eq 'Legacy'){"$profileRoot\danmakuvoice.sqlite3"}else{"$profileRoot\DanmakuVoice-native-internal\danmakuvoice.sqlite3"}
$si=[Diagnostics.ProcessStartInfo]::new($bin)
$si.UseShellExecute=$false
$si.CreateNoWindow=$true
$si.RedirectStandardOutput=$si.RedirectStandardError=$true
$si.WorkingDirectory="$root\app"
$si.Environment['TEMP']=$si.Environment['TMP']="$root\temp"
$si.Environment['LOCALAPPDATA']="$root\local"
$si.Environment['APPDATA']="$root\roaming"
$si.Environment['WEBVIEW2_USER_DATA_FOLDER']="$root\web"
$si.Environment['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS']='--disable-background-networking --disable-component-update --no-first-run --proxy-server=http://127.0.0.1:1 --disable-quic --disable-features=MediaRouter --disable-sync --mute-audio'
$si.Environment['HTTP_PROXY']=$si.Environment['HTTPS_PROXY']=$si.Environment['ALL_PROXY']='http://127.0.0.1:1'
$si.Environment['NO_PROXY']='localhost,127.0.0.1,::1'
switch($Mode){
    'Account' { $si.ArgumentList.Add('--account-profile'); $si.ArgumentList.Add($profileRoot) }
    'Offline' { $si.ArgumentList.Add('--local-profile'); $si.ArgumentList.Add($profileRoot) }
    'Legacy'  { $si.ArgumentList.Add('--data-dir'); $si.ArgumentList.Add($profileRoot); $si.ArgumentList.Add('--disable-network') }
    'Temporary' { $si.ArgumentList.Add('--offline-engine'); $si.ArgumentList.Add('--tray') }
    'Bench' { $si.RedirectStandardInput=$true; $si.ArgumentList.Add('--qa-resident'); $si.ArgumentList.Add($profileRoot) }
}
if($Prepare){& $Prepare}
$watch=[Diagnostics.Stopwatch]::StartNew()
function Write-LakeTrace($kind,$details) {
    [ordered]@{ms=$watch.ElapsedMilliseconds;utc=[DateTime]::UtcNow.ToString('o');kind=$kind;details=$details} |
        ConvertTo-Json -Compress -Depth 8 | Add-Content -LiteralPath "$run\actions.jsonl"
}
function Assert-LakeHandle([IntPtr]$Handle=$h){
    if($p.HasExited -or $Handle -eq 0 -or [LakeWin]::Owner($Handle) -ne $p.Id){throw 'Test HWND ownership changed'}
}
function Get-LakeWindow([string]$Title,[string]$Class){
    foreach($item in [LakeWin]::Windows($p.Id)){
        if($Title -and [LakeWin]::Title($item) -ceq $Title){return $item}
        if($Class -and [LakeWin]::Class($item) -ceq $Class){return $item}
    }
    return [IntPtr]::Zero
}
function Get-LakeState([IntPtr]$Handle=$h) {
    Assert-LakeHandle $Handle
    $rect=[LakeWin]::Client($Handle)
    [ordered]@{pid=$p.Id; hwnd=$Handle.ToInt64();title=[LakeWin]::Title($Handle);visible=[LakeWin]::IsWindowVisible($Handle);iconic=[LakeWin]::IsIconic($Handle)
      foreground=([LakeWin]::GetForegroundWindow() -eq $Handle);dpi=[LakeWin]::GetDpiForWindow($Handle);client=@($rect.x,$rect.y,$rect.w,$rect.h)
      exstyle=[LakeWin]::GetWindowLongW($Handle,-20);owner=([LakeWin]::GetWindow($Handle,4) -ne 0)}
}
function Get-LakeNodes {
    Assert-LakeHandle
    $a.FindAll([Windows.Automation.TreeScope]::Descendants,[Windows.Automation.Condition]::TrueCondition)
}
function Find-LakeNode([string]$Name,[string]$Kind='',[int]$Index=0,[int]$Timeout=2200) {
    $limit=$watch.ElapsedMilliseconds+$Timeout
    do {
        $matchesList=@(Get-LakeNodes | Where-Object {($_.Current.Name -ceq $Name -or $Name -ceq '*') -and (!$Kind -or $_.Current.ControlType.ProgrammaticName -eq "ControlType.$Kind")})
        if($matchesList.Count -gt $Index){return $matchesList[$Index]}
        Start-Sleep -Milliseconds 60
    }until($watch.ElapsedMilliseconds -ge $limit)
    throw "Missing visible control $Name [$Kind,$Index]"
}
function Get-LakeEntries {
    $rect=[LakeWin]::Client($h)
    foreach ($node in Get-LakeNodes){
        $r=$node.Current.BoundingRectangle
        $d=[ordered]@{name=$node.Current.Name; kind=$node.Current.ControlType.ProgrammaticName.Substring(12); focus=$node.Current.HasKeyboardFocus;enabled=$node.Current.IsEnabled;off=$node.Current.IsOffscreen; box=@(($r.X-$rect.x),($r.Y-$rect.y),$r.Width,$r.Height)}
        if($d.kind -eq 'Edit' -and !$node.Current.IsPassword){
            $tp=$null
            if($node.TryGetCurrentPattern([Windows.Automation.TextPattern]::Pattern,[ref]$tp)){
                $d['value']=$tp.DocumentRange.GetText(-1)
                $d['selection']=@($tp.GetSelection() | ForEach-Object {$_.GetText(-1)})
            }
        }
        if($d.kind -eq 'CheckBox'){
            $toggle=$null
            if($node.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern,[ref]$toggle)){$d['checked']=$toggle.Current.ToggleState.ToString()}
        }
        [pscustomobject]$d
    }
}
function Save-LakeImage([string]$Name,[IntPtr]$Handle=$h){
    Assert-LakeHandle $Handle
    if([LakeWin]::IsIconic($Handle)){throw "minimized capture $Name"}
    $r=[LakeWin]::Client($Handle)
    $bmp=[Drawing.Bitmap]::new($r.w,$r.h,[Drawing.Imaging.PixelFormat]::Format32bppRgb)
    try{
        $g=[Drawing.Graphics]::FromImage($bmp)
        try{
          $dc=$g.GetHdc()
          try{if(![LakeWin]::PrintWindow($Handle,$dc,3)){throw "PrintWindow failed $Name"}}finally{$g.ReleaseHdc($dc)}
        }finally{$g.Dispose()}
        $bmp.Save("$run\$Name.png",[Drawing.Imaging.ImageFormat]::Png)
    }finally{$bmp.Dispose()}
}
function Save-LakePage([string]$Name,[int]$Delay=0){
    if($Delay){Start-Sleep -Milliseconds $Delay}
    $state=Get-LakeState
    if(!$NoUIA){$state['nodes']=@(Get-LakeEntries)}
    $state|ConvertTo-Json -Depth 7|Set-Content -LiteralPath "$run\$Name.json"
    if(!$state.iconic -and $state.visible){ Save-LakeImage $Name }
    Write-LakeTrace 'page' $Name
}
function Send-LakeMessage([uint32]$Message,[long]$WParam=0,[long]$LParam=0,[IntPtr]$Handle=$h){
    Assert-LakeHandle $Handle
    if(![LakeWin]::PostMessageW($Handle,$Message,$WParam,$LParam)){throw 'PostMessage failed'}
}
function Send-LakeClick([int]$X,[int]$Y,[string]$Label='point',[int]$Delay=430){
    $r=[LakeWin]::Client($h)
    if($X -lt 0 -or $Y -lt 0 -or $X -ge $r.w -or $Y -ge $r.h){throw "Outside client $Label ($X,$Y)"}
    Write-LakeTrace 'click' @{label=$Label;x=$X;y=$Y;foreground=([LakeWin]::GetForegroundWindow() -eq $h)}
    $xy=($Y -shl 16) -bor $X
    Assert-LakeHandle; [LakeWin]::Click($h,$xy)
    if($Delay){Start-Sleep -Milliseconds $Delay}
}
function Invoke-LakeClick([string]$Name,[string]$Kind='Button',[int]$Index=0,[int]$Delay=430,[double]$Fraction=0.5){
    $element=Find-LakeNode $Name $Kind $Index
    $r=[LakeWin]::Client($h)
    $box=$element.Current.BoundingRectangle
    if(!$element.Current.IsEnabled -or $element.Current.IsOffscreen -or $box.Width -le 0 -or $box.Height -le 0){throw "Disabled or invisible $Name"}
    $x=$box.X-$r.x; $y=$box.Y-$r.y
    Write-LakeTrace 'hit' @{name=$element.Current.Name;kind=$Kind;rect=@($x,$y,$box.Width,$box.Height)}
    Send-LakeClick ([int]($x+$box.Width*$Fraction)) ([int]($y+$box.Height/2)) $element.Current.Name $Delay
}
function Send-LakeKey([int]$KeyCode,[int]$Delay=155){
    $scan=[LakeWin]::MapVirtualKey($KeyCode,0) -shl 16
    Write-LakeTrace 'key-state' @{key=$KeyCode;foreground=([LakeWin]::GetForegroundWindow() -eq $h)}
    Write-LakeTrace 'key' $KeyCode
    Send-LakeMessage 0x100 $KeyCode ($scan -bor 1)
    Start-Sleep -Milliseconds 45
    Send-LakeMessage 0x101 $KeyCode ($scan -bor 0xc0000001)
    if($Delay){Start-Sleep -Milliseconds $Delay}
}
function Send-LakeWheel([int]$Delta,[int]$X,[int]$Y,[int]$Delay=360){
    $r=[LakeWin]::Client($h)
    Write-LakeTrace 'wheel' @{delta=$Delta;x=$X;y=$Y}
    Assert-LakeHandle
    [LakeWin]::Wheel($h,(($Y -shl 16) -bor $X),$Delta,(((($r.y+$Y) -band 65535) -shl 16) -bor (($r.x+$X) -band 65535)))
    Start-Sleep -Milliseconds $Delay
}
function Set-LakeFront([IntPtr]$Handle=$h) {
    Assert-LakeHandle $Handle
    if([LakeWin]::GetForegroundWindow() -ne $Handle){
        try{[Windows.Automation.AutomationElement]::FromHandle($Handle).SetFocus()}catch{Write-LakeTrace 'focus-request' 'UI Automation could not focus the window root'}
        [void][LakeWin]::SetForegroundWindow($Handle)
        Start-Sleep -Milliseconds 120
    }
    if([LakeWin]::GetForegroundWindow() -ne $Handle){throw 'Cannot confirm foreground ownership'}
}
function Assert-LakeKeyboardFocus([string]$Step) {
    Assert-LakeHandle $h
    $state=Get-LakeState
    $focus=[LakeWin]::FocusState($h)
    Write-LakeTrace 'keyboard-focus' @{step=$Step;foreground=$state.foreground;active=$focus[0];keyboard=$focus[1];empty=$focus[2]}
    if(!$state.foreground -or !$state.visible -or $state.iconic -or !$focus[0] -or !$focus[1]){
        throw "Restored test window has no keyboard focus at $Step"
    }
}
function Set-LakeSize([int]$W,[int]$Hgt) {
    $scale=[LakeWin]::GetDpiForWindow($h)/96.0
    $x=if($Visible){16}else{-24000}
    $y=if($Visible){16}else{-20000}
    if(![LakeWin]::SetWindowPos($h,0,$x,$y,[int]($W*$scale),[int]($Hgt*$scale),0x14)){throw 'Placement failed'}
    Start-Sleep -Milliseconds 260
    Write-LakeTrace 'placement' (Get-LakeState)
}
function Send-LakeTray([int]$Command) {
    $trayWindow=Get-LakeWindow -Class 'DanmakuVoice.Native.Tray.1'
    if($trayWindow -eq 0 -or $Command -notin 1,2,3){throw 'Tray command unavailable'}
    Send-LakeMessage 0x111 $Command 0 $trayWindow
    Write-LakeTrace 'tray-command' $Command
    Start-Sleep -Milliseconds 320
}
function Get-LakeAuth {
    $p.Refresh()
    $mods=@($p.Modules | Where-Object {$_.ModuleName -match 'webview|doubao|tauri'} | ForEach-Object {$_.ModuleName})
    [ordered]@{modules=$mods;authWindow=(Get-LakeWindow '豆包官方网页登录').ToInt64()}
}
$h=[IntPtr]::Zero
$p=[Diagnostics.Process]::Start($si)
$stdout=$p.StandardOutput.ReadToEndAsync()
$stderr=$p.StandardError.ReadToEndAsync()
try{
    do{
        foreach($item in [LakeWin]::Windows($p.Id)){
            if([LakeWin]::IsWindowVisible($item) -and [LakeWin]::Title($item) -match '超绝可爱弹幕姬|DanmakuVoice' -and [LakeWin]::Title($item) -notmatch 'Overlay' -and [LakeWin]::Client($item).w -ge 600){$h=$item;break}
        }
        if($h -eq 0){Start-Sleep -Milliseconds 65}
    }until($h -ne 0 -or $p.HasExited -or $watch.Elapsed.TotalSeconds -gt 18)
    Assert-LakeHandle
    Write-LakeTrace 'created' (Get-LakeState)
    Set-LakeSize $Width $Height
    if(!$NoUIA){
        $a=[Windows.Automation.AutomationElement]::FromHandle($h)
        if($a.Current.ProcessId -ne $p.Id){throw 'UIA root ownership changed'}
    }
    Start-Sleep -Milliseconds 660
    Write-LakeTrace 'initial' (Get-LakeAuth)
    & $Test
    Write-LakeTrace 'complete' $true
} catch {
    Write-LakeTrace 'failed' ($_ | Out-String)
    try{if($h -ne 0 -and !$p.HasExited){Save-LakePage 'failure'}}catch{Write-LakeTrace 'failed-frame' $_.Exception.Message}
    throw
} finally {
    if(!$p.HasExited -and $h -ne 0 -and [LakeWin]::Owner($h) -eq $p.Id){[void][LakeWin]::PostMessageW($h,16,0,0)}
    if(!$p.WaitForExit(8500)){Write-LakeTrace 'forced-test-cleanup' $true; $p.Kill($true); $p.WaitForExit()}
    Write-LakeTrace 'exit' $p.ExitCode
    $stdout.Result | Set-Content -LiteralPath "$run\stdout.txt"
    $stderr.Result | Set-Content -LiteralPath "$run\stderr.txt"
    [void][LakeWin]::SetThreadDpiAwarenessContext($previousDpi)
    Write-Output $run
}
