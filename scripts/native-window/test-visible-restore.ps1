#requires -Version 7.0
# Ordinary portable EXE. Measure from tray WM_COMMAND to visible, foreground,
# DWM synchronization and an isolated client PrintWindow proof, never scanout.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [ValidateRange(1,10)][int]$Cycles=4)
$ErrorActionPreference='Stop'
if(!('RestoreClock' -as [type])){
Add-Type -TypeDefinition @"
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
public static class RestoreClock {
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window,out int pid);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr w);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr w,uint msg,IntPtr wp,IntPtr lp);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr w,uint attr,out uint v,int bytes);
    [DllImport("dwmapi.dll")] static extern int DwmFlush();
    public static double[] Restore(IntPtr w, IntPtr tray, int pid) {
        GetWindowThreadProcessId(w,out int owner); GetWindowThreadProcessId(tray,out int source);
        if(source!=pid || owner!=pid || IsWindowVisible(w))throw new Exception("Not a hidden test window");
        DwmFlush();
        var clock=Stopwatch.StartNew();
        if(!PostMessageW(tray,0x111,(IntPtr)1,IntPtr.Zero))throw new Exception("Command failed");
        double visible=-1, front=-1;
        while(clock.ElapsedMilliseconds<1350) {
            if(IsWindowVisible(w) && !IsIconic(w) &&
               DwmGetWindowAttribute(w,14,out uint cloaked,4)==0 && cloaked==0){
                if(visible<0)visible=clock.Elapsed.TotalMilliseconds;
                if(GetForegroundWindow()==w){front=clock.Elapsed.TotalMilliseconds;break;}
            }
            Thread.SpinWait(512);
        }
        var sync=DwmFlush();
        return new double[]{visible, front, sync<0 ? -1 : clock.Elapsed.TotalMilliseconds};
    }
}
"@
}
& "$PSScriptRoot\window.ps1" -Mode Direct -Exe $Exe -OutputDirectory $OutputDirectory -Visible -Test {
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    $tray=Get-LakeWindow -Class 'DanmakuVoice.Native.Tray.1'
    foreach($output in $false,$true){
        if($output){
            Invoke-LakeClick '设置'
            Invoke-LakeClick 'OBS 叠加层'
            Invoke-LakeClick '打开透明窗' -Delay 680
            Invoke-LakeClick '关闭设置'
        }
        foreach($n in 1..$Cycles){
            Send-LakeTray 3
            Assert-LakeHandle $tray
            $times=[RestoreClock]::Restore($h,$tray,$p.Id)
            $s=Get-LakeState
            Write-LakeTrace 'outside' @{overlay=$output;n=$n;visible=$times[0];foreground=$times[1];sync=$times[2];main=$s}
            if($times[0] -lt 0 -or !$s.visible -or $s.iconic){throw 'No visible lake after tray return'}
            if($n -eq 1){Save-LakePage "first-$output"}
            [void](Find-LakeNode '选择声音' Button)
            Set-LakeFront
            Start-Sleep -Milliseconds 220
        }
    }
    Invoke-LakeClick '设置'
    Invoke-LakeClick 'OBS 叠加层'
    Invoke-LakeClick '关闭透明窗'
}
