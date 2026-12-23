# Runs Camdok on a build machine and takes pictures of it, so a change can be
# looked at without touching anyone's desktop.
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
    language = 'tr'; appearance = 'dark'; menuBarAppearance = 'black'; magnifiedSize = 64
    dockEdgeGap = 14; dockClock = $true; genie = $false; windowButtons = $true
    menuBarNotchPanel = $true; menuBarIslandHoverExpand = $true; menuBarShelf = $true; menuBarHiddenTabs = @()
} | ConvertTo-Json | Set-Content "$dizin\config.json" -Encoding utf8

# A song for the notch, played by a process of its own.
$calar = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "$PSScriptRoot\calar.ps1"

$is = Start-Process "$Program\camdok.exe" -PassThru
Start-Sleep 8
$orta = [int]($ekran.Width / 2)
Move-To $orta 600
# An app opening and closing, as a row of small pictures of the movement.
function Save-Motion($ad) {
    $kareler = New-Object Collections.ArrayList
    $saat = [Diagnostics.Stopwatch]::StartNew()
    while ($saat.ElapsedMilliseconds -lt 4000 -and $kareler.Count -lt 80) {
        $b = New-Object Drawing.Bitmap $ekran.Width, $ekran.Height
        $g = [Drawing.Graphics]::FromImage($b); $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $g.Dispose()
        $k = New-Object Drawing.Bitmap $b, 480, 270; $b.Dispose()
        [void]$kareler.Add(@($saat.ElapsedMilliseconds, $k)); Start-Sleep -Milliseconds 15
    }
    $tuval = New-Object Drawing.Bitmap 2400, ([int][math]::Ceiling($kareler.Count / 5) * 270)
    $g = [Drawing.Graphics]::FromImage($tuval); $yazi = New-Object Drawing.Font 'Arial', 14
    foreach ($i in 0..($kareler.Count - 1)) {
        $x = ($i % 5) * 480; $y = [math]::Floor($i / 5) * 270
        $g.DrawImage($kareler[$i][1], $x, $y, 480, 270)
        $g.DrawString("$($kareler[$i][0]) ms", $yazi, [Drawing.Brushes]::Yellow, $x + 4, $y + 4)
    }
    $tuval.Save((Join-Path $Cikti "$ad.png")); $g.Dispose(); $tuval.Dispose(); "resim $ad"
}
[void](Start-Process powershell -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', 'Start-Sleep 1; Start-Process notepad')
Save-Motion '0-acilis'; $not = Get-Process notepad | Select-Object -First 1
Start-Sleep 1; [void]$not.CloseMainWindow(); Save-Motion '0-kapanis'
$not = Start-Process notepad -PassThru; Start-Sleep 3
Move-To $orta 600; Start-Sleep 1; Save-Shot '1-masaustu'
# The clock's own panel: a month on, back, a countdown, closed by a click beside it.
Invoke-Click 1097 ($ekran.Height - 47); Start-Sleep 1; Move-To $orta 500; Start-Sleep 1; Save-Shot '1-saat'
[Windows.Forms.SendKeys]::SendWait('{RIGHT}'); Start-Sleep 1; Save-Shot '1-saat-ocak'
[Windows.Forms.SendKeys]::SendWait('{HOME}'); Start-Sleep 1
Invoke-Click (1097 + 84) ($ekran.Height - 130); Start-Sleep 3; Save-Shot '1-saat-sayac'
Invoke-Click $orta 500; Start-Sleep 1; Save-Shot '1-saat-kapali'
# Two notifications of PowerShell's, for the tab and its button.
$kimlik = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
[void][Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
[void][Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom, ContentType = WindowsRuntime]
foreach ($yazi in 'Birinci', 'Ikinci') {
    $x = New-Object Windows.Data.Xml.Dom.XmlDocument
    $x.LoadXml("<toast><visual><binding template='ToastGeneric'><text>$yazi bildirim</text><text>Deneme</text></binding></visual></toast>")
    try { [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($kimlik).Show((New-Object Windows.UI.Notifications.ToastNotification $x)) } catch { "bildirim: $_" }
}
function Get-Toasts { @([Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory($kimlik)).Count }
Start-Sleep 8; "bildirim once $(Get-Toasts)"
Move-To $orta 14; Start-Sleep 2; Save-Shot '2-centik'
Invoke-Click ($orta + 20) 143; Start-Sleep 1; Save-Shot '2-ses-0'
# Louder, by the button beside the song, one click after another.
foreach ($i in 1..3) { Invoke-Click ($orta + 93) 143; Start-Sleep 1; Save-Shot "2-ses-$i" }
Invoke-Click ($orta + 93) 143; Start-Sleep 1
# The tabs sit on one centred line at the top of the panel.
$n = 10; $adim = 21
foreach ($i in 1..($n - 2)) {
    Invoke-Click ([int]($orta - ($n * $adim + 9) / 2 + $i * $adim + 10)) 20
    Start-Sleep -Milliseconds 900; Save-Shot ('3-sekme-{0:00}' -f $i)
    if ($i -eq 6) { foreach ($k in 1..3) { Invoke-Click ($orta - 152) 184; Start-Sleep 1; Save-Shot "3-ses-$k" }; Invoke-Click ($orta - 152) 184; Start-Sleep 1 }
    if ($i -eq 2) { Invoke-Click ($orta + 150) 46; Start-Sleep 2; Save-Shot '3-temizlendi'; "bildirim sonra $(Get-Toasts)" }
}
Stop-Process -Id $not.Id -ErrorAction SilentlyContinue
Move-To $orta 600; Start-Sleep 2
Invoke-Click ($orta - 60) ($ekran.Height - 45) -Sag; Start-Sleep 1; Save-Shot '4-sag-tik'
Invoke-Click $orta 500; Start-Sleep 1

# The control panel: opened once, then three times in a row, as an impatient
# double click does. Either way one window has to be on screen.
foreach ($kez in 1, 3) {
    1..$kez | ForEach-Object { Start-Process "$Program\camdok-settings.exe"; Start-Sleep -Milliseconds 150 }
    Start-Sleep 12; Save-Shot "5-panel-$kez"
    if ($kez -eq 1) {
        Invoke-Click 595 276; Start-Sleep 2; Save-Shot '5-gorunum'
        foreach ($i in 1..3) { Invoke-Click 1408 795; Start-Sleep 1; Save-Shot "5-gorunum-$i" }
    }
    "panel, $kez kez: $([Fare]::Windows('camdok-settings'))"
    Get-Process camdok-settings -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2
}
Get-Process camdok* | ForEach-Object { "$($_.Name) $($_.Id) $([math]::Round($_.PrivateMemorySize64 / 1MB, 1)) MB" }
Stop-Process -Id $calar.Id -ErrorAction SilentlyContinue; Start-Sleep 12
Move-To $orta 600; Start-Sleep 1; Move-To $orta 14; Start-Sleep 2; Save-Shot '6-muzik-yok'
$tarayici = Start-Process msedge -PassThru -ArgumentList '--no-first-run', '--start-maximized', 'about:blank'
Start-Sleep 8; Move-To $orta 600; Start-Sleep 1; Save-Shot '7-tarayici'
Get-Process msedge -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
# Both bars hidden until the pointer reaches them, and most items turned off.
Start-Process "$Program\camdok.exe" '--quit' -Wait; Start-Sleep 3
$ayar = Get-Content "$dizin\config.json" -Raw | ConvertFrom-Json
$ayar | Add-Member -Force menuBarNotchOnly $false
$ayar | Add-Member -Force autoHide $true; $ayar | Add-Member -Force menuBarAutoHide $true
$ayar | Add-Member -Force menuBarHiddenItems @('appName', 'controlCenter', 'network', 'hiddenIcons')
$ayar | ConvertTo-Json -Depth 9 | Set-Content "$dizin\config.json" -Encoding utf8
$is = Start-Process "$Program\camdok.exe" -PassThru; Start-Sleep 8
Move-To $orta 600; Start-Sleep 3; Save-Shot '8-gizli'
Move-To 300 0; Start-Sleep 2; Save-Shot '8-ust-acik'
Invoke-Click ($ekran.Width - 60) 14; Start-Sleep 2; Save-Shot '8-ust-saat'; Invoke-Click $orta 700; Start-Sleep 1
Move-To $orta 600; Start-Sleep 2; Move-To $orta ($ekran.Height - 1); Start-Sleep 2; Save-Shot '8-alt-acik'
Get-Content "$env:LOCALAPPDATA\Camdok\camdok.log" -Tail 40 -ErrorAction SilentlyContinue
Start-Process "$Program\camdok.exe" '--quit' -Wait
Stop-Process -Id $calar.Id -ErrorAction SilentlyContinue
