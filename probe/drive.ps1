param([string]$Exe, [string]$Out, [int]$Seconds = 420, [int]$Seed = 1)
$ErrorActionPreference = 'Stop'
Add-Type -ReferencedAssemblies System.Drawing @"
using System;using System.Text;using System.Runtime.InteropServices;
public static class W {
 public delegate bool Each(IntPtr w, IntPtr d);
 [StructLayout(LayoutKind.Sequential)] public struct R { public int L,T,Rt,B; }
 [DllImport("user32.dll")] public static extern bool EnumWindows(Each e, IntPtr d);
 [DllImport("user32.dll")] public static extern int GetWindowThreadProcessId(IntPtr w, out int p);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr w);
 [DllImport("user32.dll")] public static extern bool IsHungAppWindow(IntPtr w);
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, out R r);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr w);
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x,int y);
 [DllImport("user32.dll")] public static extern void mouse_event(uint f,int x,int y,int d,UIntPtr e);
 [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
 [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint k, uint m);
 [DllImport("user32.dll",SetLastError=true)] public static extern IntPtr SendMessageTimeout(IntPtr w,uint m,IntPtr a,IntPtr b,uint f,uint t,out IntPtr r);
 public static IntPtr Find(int pid){ IntPtr f=IntPtr.Zero; int best=10000; EnumWindows((w,d)=>{int p;GetWindowThreadProcessId(w,out p);R r;if(p==pid&&IsWindowVisible(w)&&GetWindowRect(w,out r)){int a=(r.Rt-r.L)*(r.B-r.T);if(a>best){best=a;f=w;}}return true;},IntPtr.Zero);return f;}
 public static void Key(byte k){ byte s=(byte)MapVirtualKey(k,0); keybd_event(k,s,0,UIntPtr.Zero); keybd_event(k,s,2,UIntPtr.Zero); }
 public static void Click(int x,int y){ SetCursorPos(x,y); mouse_event(2,0,0,0,UIntPtr.Zero); mouse_event(4,0,0,0,UIntPtr.Zero); }
 public static void Front(IntPtr w){ keybd_event(0x12,0,0,UIntPtr.Zero); SetForegroundWindow(w); keybd_event(0x12,0,2,UIntPtr.Zero); }
 public static long Ping(IntPtr w,uint t){ var c=System.Diagnostics.Stopwatch.StartNew(); IntPtr r; IntPtr ok=SendMessageTimeout(w,0,IntPtr.Zero,IntPtr.Zero,0,t,out r); return ok==IntPtr.Zero?-c.ElapsedMilliseconds:c.ElapsedMilliseconds; }
 [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr w,uint m,IntPtr a,IntPtr b);
 [DllImport("imm32.dll")] public static extern IntPtr ImmGetDefaultIMEWnd(IntPtr w);
 public static void Mode(IntPtr w,int m){ IntPtr r; IntPtr i=ImmGetDefaultIMEWnd(w); SendMessageTimeout(i,0x283,(IntPtr)6,(IntPtr)1,0,2000,out r); SendMessageTimeout(i,0x283,(IntPtr)2,(IntPtr)m,0,2000,out r); }
 public static int ModeNow(IntPtr w){ IntPtr r; SendMessageTimeout(ImmGetDefaultIMEWnd(w),0x283,(IntPtr)1,IntPtr.Zero,0,2000,out r); return (int)r; }
 public static void Wheel(int d){ mouse_event(0x800,0,0,d,UIntPtr.Zero); }
 public static void Close(IntPtr w){ PostMessage(w,0x10,IntPtr.Zero,IntPtr.Zero); }
 public static void Shot(string p){ Add(p); }
 static void Add(string p){ var b=new System.Drawing.Bitmap(1280,900); using(var g=System.Drawing.Graphics.FromImage(b)) g.CopyFromScreen(0,0,0,0,b.Size); b.Save(p); }
}
"@
New-Item -ItemType Directory -Force $Out | Out-Null
$script:app = $null; $script:win = [IntPtr]::Zero; $script:round = 0
function Open-Window {
  $script:round++
  $script:app = Start-Process $Exe -ArgumentList window -PassThru -RedirectStandardError "$Out\window-$round.err"
  $null = $app.Handle
  $script:win = [IntPtr]::Zero
  foreach ($i in 1..400) { $script:win = [W]::Find($app.Id); if ($win -ne [IntPtr]::Zero) { break }; Start-Sleep -Milliseconds 25 }
  if ($win -eq [IntPtr]::Zero) { throw "no window in round $round" }
  [W]::Front($win)
}
function Modules($name) {
  $app.Refresh(); $app.Modules | ForEach-Object FileName | Out-File "$Out\modules-$name.txt"
  $inputs = $app.Modules | Where-Object { $_.FileName -match 'InputMethod|IMK|IME|textinput|msctf' } | ForEach-Object FileName
  "modules $name $($app.Modules.Count): $($inputs -join ' ')"
}
$other = Start-Process notepad -PassThru; Start-Sleep 3
$otherWin = [W]::Find($other.Id)
Open-Window
$random = [Random]::new($Seed)
$korean = 'TOFH','EKF','ZJVLSMS','RKSKEK','TKWLSDMF','DHSMF','WNTPDY','RUFRHK','DLFWJD','QKF'
$english = 'pc','api','ok','css','mac','pdf','usb'
$worst = 0; $hangs = 0; $steps = 0; $began = Get-Date
function Dump($why) {
  $script:hangs++
  "HANG $why at step $steps after $([int]((Get-Date)-$began).TotalSeconds)s hung=$([W]::IsHungAppWindow($win)) cpu=$((Get-Process -Id $app.Id).CPU)"
  $cdb = 'C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe'
  if (Test-Path $cdb) { & $cdb -pv -p $app.Id -y "$(Split-Path $Exe);srv*C:\sym*https://msdl.microsoft.com/download/symbols" -lines -c '~*kn 60; qd' | Out-File "$Out\stack-$hangs.txt" }
  else { 'no cdb' }
  if ($hangs -le 2) { rundll32 C:\Windows\System32\comsvcs.dll MiniDump $app.Id "$Out\hang-$hangs.dmp" full; Start-Sleep 5 }
  try { [W]::Shot("$Out\hang-$hangs.png") } catch {}
}
function Check {
  if ($app.HasExited) { "EXITED code $($app.ExitCode) at step $steps"; return $false }
  $ms = [W]::Ping($win, 2000)
  if ($ms -lt 0) { Dump 'no answer in 2 s'; $again = [W]::Ping($win, 30000); "after: $again" }
  elseif ($ms -gt $script:worst) { $script:worst = $ms; "slowest answer so far $ms ms at step $steps" }
  return $true
}
function Letters($word) { foreach ($c in $word.ToUpper().ToCharArray()) { [W]::Key([byte][char]$c); Start-Sleep -Milliseconds $random.Next(5, $script:pace) } }
$opened = Get-Date
while (((Get-Date) - $began).TotalSeconds -lt $Seconds) {
  $steps++
  if ($steps -eq 1) { [W]::Shot("$Out\start.png"); Modules 'start' }
  if ($steps -eq 60) { Modules 'typed'; "mode $([W]::ModeNow($win))" }
  if (((Get-Date) - $opened).TotalSeconds -gt 45) {
    "round $round closes at step $steps"
    [W]::Close($win)
    if (-not $app.WaitForExit(8000)) { Dump 'did not close in 8 s'; Stop-Process -Id $app.Id -Force; Start-Sleep 1 }
    Open-Window; $opened = Get-Date
  }
  $script:pace = 6, 20, 60, 130 | Get-Random
  if ([W]::GetForegroundWindow() -ne $win) { [W]::Front($win) }
  switch ($random.Next(0, 16)) {
    { $_ -lt 5 } { [W]::Mode($win, 1); foreach ($n in 1..$random.Next(1, 4)) { Letters ($korean[$random.Next($korean.Count)]) }; break }
    { $_ -lt 8 } { if ($random.Next(2)) { [W]::Key(0x15) } else { [W]::Mode($win, 0) }; Letters ($english[$random.Next($english.Count)]); if ($random.Next(2)) { [W]::Key(0x15) } else { [W]::Mode($win, 1) }; break }
    8 { [W]::Key(0x20); break }
    9 { foreach ($n in 1..$random.Next(1, 6)) { [W]::Key(0x08); Start-Sleep -Milliseconds 20 }; break }
    10 { [W]::Key(0x0D); break }
    11 { [W]::Key(0x20); [W]::Key(0x0D); break }
    12 { $r = [W+R]::new(); [void][W]::GetWindowRect($win, [ref]$r); [W]::Click($r.L + 200 + $random.Next(300), $r.B - 45); if ($random.Next(2)) { foreach ($n in 1..8) { [W]::Wheel((120, -120)[$random.Next(2)]); Start-Sleep -Milliseconds 15 } }; break }
    13 { [W]::Key((0x25, 0x26, 0x27, 0x28)[$random.Next(4)]); break }
    14 { [W]::Front($otherWin); Start-Sleep -Milliseconds $random.Next(20, 300); [W]::Front($win); break }
    15 { [W]::Key(0x15); break }
  }
  $said = @(Check); $said | Where-Object { $_ -is [string] }
  if ($said[-1] -eq $false) { break }
  if ($steps % 100 -eq 0) { try { [W]::Shot("$Out\step-$steps.png") } catch {} }
}
try { [W]::Shot("$Out\end.png") } catch {}
"steps $steps, worst $worst ms, hangs $hangs, exited $($app.HasExited)"
Get-WinEvent -FilterHashtable @{LogName='Application'; Id=1000,1001,1002} -ErrorAction SilentlyContinue | Where-Object Message -match 'dotori' | Format-List TimeCreated, Id, Message
