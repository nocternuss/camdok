# Clicks the dock, the notch and Launchpad on a build machine and lists what
# each click opened.
param([string]$Program = 'camdok', [string]$Cikti = 'ekran')
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Cikti | Out-Null
$Program = (Resolve-Path $Program).Path
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force } catch { "cozunurluk: $_" }

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @'
using System; using System.Text; using System.Diagnostics; using System.Runtime.InteropServices;
public static class Fare {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, IntPtr c, uint d);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsHungAppWindow(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  static string Name(IntPtr h) {
    uint p; GetWindowThreadProcessId(h, out p); string n = "?";
    try { n = Process.GetProcessById((int)p).ProcessName; } catch { }
    var t = new StringBuilder(60); GetWindowText(h, t, 60); return n + "'" + t + "'";
  }
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(long p);
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static string At(int x, int y) { return Name(GetAncestor(WindowFromPoint(((long)y << 32) | (uint)x), 2)); }
  public static string Send(string c, uint m) { var h = FindWindow(c, null); return h + " " + PostMessage(h, m, IntPtr.Zero, IntPtr.Zero); }
  public static string Front() { return Name(GetForegroundWindow()); }
  public static string[] All() {
    var o = new System.Collections.Generic.List<string>();
    EnumWindows((h, l) => { if (IsWindowVisible(h)) o.Add(h + " " + Name(h)); return true; }, IntPtr.Zero);
    return o.ToArray();
  }
  public static string Windows(string name) {
    var o = new StringBuilder();
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      try { if (Process.GetProcessById((int)p).ProcessName != name) return true; } catch { return true; }
      var c = new StringBuilder(80); GetClassName(h, c, 80);
      if (c.ToString() == "Tauri Window") o.Append("[visible=" + IsWindowVisible(h) + " frozen=" + IsHungAppWindow(h) + "]");
      return true;
    }, IntPtr.Zero);
    return o.Length == 0 ? "no window" : o.ToString();
  }
}
'@
[void][Fare]::SetProcessDPIAware()
# Servers come with animations off.
[void][Fare]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 3)
$ekran = [Windows.Forms.Screen]::PrimaryScreen.Bounds
"ekran $($ekran.Width)x$($ekran.Height)"

function Save-Shot($ad) {
    $b = New-Object Drawing.Bitmap $ekran.Width, $ekran.Height
    $g = [Drawing.Graphics]::FromImage($b)
    $g.CopyFromScreen(0, 0, 0, 0, $b.Size)
    $b.Save((Join-Path $Cikti "$ad.png")); $g.Dispose(); $b.Dispose(); "resim $ad"
}
# A few small steps, as a hand would: hovering needs movement.
function Move-To($x, $y) {
    foreach ($i in 6..0) { [void][Fare]::SetCursorPos($x + $i, $y + $i); Start-Sleep -Milliseconds 30 }
}
function Invoke-Click($x, $y, [switch]$Sag) {
    Move-To $x $y
    $f = if ($Sag) { 8, 16 } else { 2, 4 }
    foreach ($k in $f) { [Fare]::mouse_event($k, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 60 }
}


$dizin = "$env:APPDATA\Camdok"
New-Item -ItemType Directory -Force $dizin | Out-Null
@{
    language = 'tr'; appearance = 'black'; menuBarAppearance = 'black'; magnifiedSize = 64
    dockEdgeGap = 14; dockClock = $true; genie = $false; windowButtons = $true; weather = $false
    menuBarNotchPanel = $true; menuBarIslandHoverExpand = $true; menuBarShelf = $true; menuBarHiddenTabs = @()
    pinned = @("$env:WINDIR\explorer.exe".ToLower(), "$env:WINDIR\system32\notepad.exe".ToLower())
    search = @{ enabled = $true; onDemand = $true; style = 'launchpad'; hotkey = 'Win+S' }
} | ConvertTo-Json | Set-Content "$dizin\config.json" -Encoding utf8

Start-Process "$Program\camdok.exe"
Start-Sleep 8
$orta = [int]($ekran.Width / 2)
# What a click changed: windows that appeared, and the one in front.
function Test-Click($ad, $x, $y, $bekle = 4) {
    $once = [Fare]::All()
    Invoke-Click $x $y
    Start-Sleep $bekle
    $yeni = [Fare]::All() | Where-Object { $once -notcontains $_ -and $_ -notmatch "^\d+ camdok'" }
    "TIK $ad ($x,$y): yeni=[$($yeni -join '; ')] onde=$([Fare]::Front())"
    Save-Shot $ad | Out-Null
}
Move-To $orta 600; Start-Sleep 1; Save-Shot 'a-once'
$y = $ekran.Height - 45
foreach ($x in 720, 780, 840, 900) { Test-Click "b-dock-$x" $x $y; Move-To $orta 600; Start-Sleep 1 }
Test-Click 'c-dock-tekrar' 840 $y; Move-To $orta 600
# The notch: the page of shortcuts holds the calculator.
Move-To $orta 14; Start-Sleep 2
Invoke-Click ([int]($orta - (10 * 21 + 9) / 2 + 7 * 21 + 10)) 20; Start-Sleep 1
Test-Click 'd-centik-not' ($orta - 88) 108 6
Move-To $orta 600; Start-Sleep 1
# Beside the notch the pointer reaches the window below; on it, the notch.
$tam = Start-Process notepad -PassThru -WindowStyle Maximized; Start-Sleep 4
"UST sol=$([Fare]::At(300, 8)) sag=$([Fare]::At(1600, 8)) orta=$([Fare]::At($orta, 8))"
Save-Shot 'd-tam-ekran'
# The switches: before, then after the second tile and the third power mode.
Move-To $orta 14; Start-Sleep 2
Invoke-Click ([int]($orta - (10 * 21 + 9) / 2 + 6 * 21 + 10)) 20; Start-Sleep 3; Save-Shot 'd-kontrol-once'
Invoke-Click $orta 60; Start-Sleep 2; Save-Shot 'd-kontrol-odak'
Invoke-Click ($orta + 110) 180; Start-Sleep 2; Save-Shot 'd-kontrol-guc'
powercfg /getactivescheme
Move-To $orta 600; Start-Sleep 2; Stop-Process -Id $tam.Id -ErrorAction SilentlyContinue
# The Windows key: the hook leaves injected ones to Windows, so what it sends
# to the dock is sent here. Twice: it opens and closes.
foreach ($kez in 1, 2) {
    "WIN $kez : $([Fare]::Send('CamdokWindow', 0x8000 + 16))"; Start-Sleep 5
    "  onde=$([Fare]::Front())"; Save-Shot "d-win-$kez"
}
# Launchpad, from the dock's Start button: its first icon, then a typed name.
foreach ($deneme in 1, 2) {
    Start-Process "$Program\camdok.exe" "--search-worker $((Get-Process camdok)[0].Id) --open"
    Start-Sleep 4; Save-Shot "e-launchpad-$deneme"
    if ($deneme -eq 1) { Test-Click 'f-launchpad-tik' 500 330 6 }
    else {
        $once = [Fare]::All()
        [Windows.Forms.SendKeys]::SendWait('paint'); Start-Sleep 2; Save-Shot 'g-launchpad-yazi'
        [Windows.Forms.SendKeys]::SendWait('{ENTER}'); Start-Sleep 6
        "ENTER: yeni=[$(([Fare]::All() | Where-Object { $once -notcontains $_ }) -join '; ')] onde=$([Fare]::Front())"
        Save-Shot 'h-launchpad-enter'
    }
}
Get-Process camdok* | ForEach-Object { "$($_.Name) $($_.Id) $($_.StartTime.ToString('HH:mm:ss'))" }
Get-Content "$env:LOCALAPPDATA\Camdok\camdok.log" -Tail 40 -Encoding utf8
Start-Process "$Program\camdok.exe" '--quit' -Wait
