<#
.SYNOPSIS
  Run a bash script in the background without getting in the way of whoever is using the computer.
.DESCRIPTION
  Everything the script starts runs on a desktop of its own, which is never shown and takes no focus,
  at the lowest priority, on a third of the processor. While a program fills the screen (a game, a
  film) it is held to almost nothing. Whatever is left when the script ends is closed.
.EXAMPLE
  powershell -File packaging/windows/leve.ps1 -Script C:\tmp\build.sh
#>
param([Parameter(Mandatory)] [string] $Script, [int] $Percent = 33, [int] $BusyPercent = 4)
$ErrorActionPreference = 'Stop'
$env:CARGO_BUILD_JOBS = '3'
$env:RUST_TEST_THREADS = '2'
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Text; using System.ComponentModel;
public static class Quiet {
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] struct SI { public int cb; public string r, desktop, title; public int x,y,w,h,cx,cy,fill,flags; public short show, r2; public IntPtr r3, i, o, e; }
  [StructLayout(LayoutKind.Sequential)] struct PI { public IntPtr p, t; public int pid, tid; }
  [StructLayout(LayoutKind.Sequential)] struct Basic { public long a, b; public uint flags; public UIntPtr min, max; public uint active; public UIntPtr affinity; public uint priority, sched; }
  [StructLayout(LayoutKind.Sequential)] struct Ext { public Basic basic; public ulong i0,i1,i2,i3,i4,i5; public UIntPtr m0,m1,m2,m3; }
  [StructLayout(LayoutKind.Sequential)] struct Rate { public uint flags, rate; }
  [StructLayout(LayoutKind.Sequential)] struct R { public int l,t,r,b; }
  [StructLayout(LayoutKind.Sequential)] struct MI { public int cb; public R monitor, work; public uint flags; }
  [DllImport("user32", SetLastError=true, CharSet=CharSet.Unicode)] static extern IntPtr CreateDesktop(string n, IntPtr d, IntPtr m, int f, uint a, IntPtr s);
  [DllImport("kernel32", SetLastError=true, CharSet=CharSet.Unicode)] static extern bool CreateProcess(string a, StringBuilder c, IntPtr pa, IntPtr ta, bool inherit, uint flags, IntPtr env, string dir, ref SI si, out PI pi);
  [DllImport("kernel32", SetLastError=true)] static extern IntPtr CreateJobObject(IntPtr a, string n);
  [DllImport("kernel32", SetLastError=true)] static extern bool SetInformationJobObject(IntPtr j, int k, ref Ext v, int n);
  [DllImport("kernel32", SetLastError=true)] static extern bool SetInformationJobObject(IntPtr j, int k, ref Rate v, int n);
  [DllImport("kernel32", SetLastError=true)] static extern bool AssignProcessToJobObject(IntPtr j, IntPtr p);
  [DllImport("kernel32")] static extern uint ResumeThread(IntPtr t);
  [DllImport("kernel32")] static extern bool TerminateProcess(IntPtr p, uint c);
  [DllImport("kernel32")] static extern uint WaitForSingleObject(IntPtr h, uint ms);
  [DllImport("kernel32")] static extern bool GetExitCodeProcess(IntPtr h, out int c);
  [DllImport("kernel32")] static extern IntPtr GetStdHandle(int n);
  [DllImport("kernel32")] static extern bool SetHandleInformation(IntPtr h, uint m, uint f);
  [DllImport("shell32")] static extern int SHQueryUserNotificationState(out int s);
  [DllImport("user32")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32")] static extern bool GetWindowRect(IntPtr w, out R r);
  [DllImport("user32")] static extern IntPtr MonitorFromWindow(IntPtr w, uint f);
  [DllImport("user32")] static extern bool GetMonitorInfo(IntPtr m, ref MI i);
  [DllImport("user32", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr w, StringBuilder s, int n);
  static void Ok(bool ok) { if (!ok) throw new Win32Exception(); }
  /// A program fills a whole screen: a game, a film, a presentation.
  public static bool Busy() {
    int s; if (SHQueryUserNotificationState(out s) == 0 && (s == 2 || s == 3 || s == 4)) return true;
    IntPtr w = GetForegroundWindow(); if (w == IntPtr.Zero) return false;
    var c = new StringBuilder(64); GetClassName(w, c, 64); string n = c.ToString();
    if (n == "Progman" || n == "WorkerW" || n == "XamlExplorerHostIslandWindow") return false;
    R r; var m = new MI(); m.cb = Marshal.SizeOf(m);
    if (!GetWindowRect(w, out r) || !GetMonitorInfo(MonitorFromWindow(w, 2), ref m)) return false;
    return r.l <= m.monitor.l && r.t <= m.monitor.t && r.r >= m.monitor.r && r.b >= m.monitor.b;
  }
  static void Cap(IntPtr job, int percent) { var r = new Rate { flags = 1 | 4, rate = (uint)percent * 100 }; Ok(SetInformationJobObject(job, 15, ref r, 8)); }
  public static int Run(string command, string dir, int percent, int busyPercent) {
    IntPtr desk = CreateDesktop("PhotoMesaTestes", IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero); Ok(desk != IntPtr.Zero);
    IntPtr job = CreateJobObject(IntPtr.Zero, null); Ok(job != IntPtr.Zero);
    var x = new Ext(); x.basic.flags = 0x20 | 0x2000; x.basic.priority = 0x40; // idle priority, closed with the job
    Ok(SetInformationJobObject(job, 9, ref x, Marshal.SizeOf(x)));
    bool busy = Busy(); Cap(job, busy ? busyPercent : percent);
    var si = new SI { desktop = "WinSta0\\PhotoMesaTestes", flags = 0x100, i = GetStdHandle(-10), o = GetStdHandle(-11), e = GetStdHandle(-12) }; si.cb = Marshal.SizeOf(si);
    foreach (var h in new[] { si.i, si.o, si.e }) SetHandleInformation(h, 1, 1);
    PI pi; Ok(CreateProcess(null, new StringBuilder(command), IntPtr.Zero, IntPtr.Zero, true, 0x4 | 0x40 | 0x08000000, IntPtr.Zero, dir, ref si, out pi));
    if (!AssignProcessToJobObject(job, pi.p)) { var e = new Win32Exception(); TerminateProcess(pi.p, 1); throw e; }
    ResumeThread(pi.t);
    while (WaitForSingleObject(pi.p, 2000) == 0x102) { bool now = Busy(); if (now != busy) { busy = now; Cap(job, busy ? busyPercent : percent); } }
    int code; GetExitCodeProcess(pi.p, out code); return code;
  }
}
'@
$bash = 'C:\Program Files\Git\bin\bash.exe'
exit [Quiet]::Run("`"$bash`" `"$((Resolve-Path $Script).Path -replace '\\','/')`"", (Get-Location).Path, $Percent, $BusyPercent)
