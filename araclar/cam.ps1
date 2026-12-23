# The see-through launcher over a colourful window: how fast it opens cold and
# warm, its chips, scrolling, typing and menu. Then the notch over a game.
param([string]$Program = 'camdok', [string]$Cikti = 'ekran', [switch]$Oyun)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Cikti | Out-Null
$Program = (Resolve-Path $Program).Path
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force } catch { "cozunurluk: $_" }

Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Fare {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, IntPtr c, uint d);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr h, int c);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, int d, IntPtr e);
  public static void Wheel(int d) { mouse_event(0x800, 0, 0, d, IntPtr.Zero); }
  public static void Button(bool down) { mouse_event(down ? 2u : 4u, 0, 0, 0, IntPtr.Zero); }
  public static void Right() { mouse_event(8, 0, 0, 0, IntPtr.Zero); mouse_event(16, 0, 0, 0, IntPtr.Zero); }
  public static bool Minimize(string t) { return ShowWindowAsync(FindWindow(null, t), 6); }
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static bool Send(string c, uint m) { return PostMessage(FindWindow(c, null), m, IntPtr.Zero, IntPtr.Zero); }
}
'@
[void][Fare]::SetProcessDPIAware()
# Servers come with animations off.
[void][Fare]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 3)
$ekran = [Windows.Forms.Screen]::PrimaryScreen.Bounds
function Save-Shot($ad) {
    $b = New-Object Drawing.Bitmap $ekran.Width, $ekran.Height
    $g = [Drawing.Graphics]::FromImage($b)
    $g.CopyFromScreen(0, 0, 0, 0, $b.Size)
    $b.Save((Join-Path $Cikti "$ad.png")); $g.Dispose(); $b.Dispose(); "resim $ad"
}
function Save-Motion($ad, $sure = 1600) {
    $kareler = New-Object Collections.ArrayList
    $saat = [Diagnostics.Stopwatch]::StartNew()
    while ($saat.ElapsedMilliseconds -lt $sure -and $kareler.Count -lt 80) {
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

$dizin = "$env:APPDATA\Camdok"
New-Item -ItemType Directory -Force $dizin | Out-Null
@{
    language = 'tr'; appearance = 'black'; menuBarAppearance = 'black'; dockEdgeGap = 14; dockClock = $true
    genie = $true; windowButtons = $true; weather = $false; iconTiles = $false; iconTileStyle = 'dark'
    dockAutoHideSpeed = 'normal'; menuBarIslandHoverExpand = $true; autoHide = $true
    search = @{ enabled = $true; onDemand = $true; style = 'launchpad'; hotkey = 'Win+S'; showFiles = $false; showFolders = $false }
} | ConvertTo-Json | Set-Content "$dizin\config.json" -Encoding utf8
Set-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize EnableTransparency 1
# Something with colours and text, to see how much of it shows.
$renk = @"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
`$f = New-Object Windows.Forms.Form; `$f.WindowState = 'Maximized'; `$f.Text = 'Renkli'
`$f.Add_Paint({ param(`$s, `$e)
  `$r = `$f.ClientRectangle; if (`$r.Width -lt 1) { return }
  `$b = New-Object Drawing.Drawing2D.LinearGradientBrush `$r, ([Drawing.Color]::OrangeRed), ([Drawing.Color]::RoyalBlue), 30
  `$e.Graphics.FillRectangle(`$b, `$r); `$y = New-Object Drawing.Font 'Arial', 30
  foreach (`$i in 0..18) { `$e.Graphics.DrawString('Arkadaki pencere saydam panelin altindan gorunmeli ' * 2, `$y, [Drawing.Brushes]::White, 20, `$i * 54) } })
[void]`$f.ShowDialog()
"@
$renk | Set-Content "$env:TEMP\renk.ps1" -Encoding utf8
$arka = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-File', "$env:TEMP\renk.ps1"
[void][Fare]::SetCursorPos(960, 1000)
$dok = Start-Process "$Program\camdok.exe" -PassThru; Start-Sleep 12
function Open-Cold { Start-Process "$Program\camdok.exe" -ArgumentList '--search-worker', $dok.Id, '--open' }
function Switch-Pad { [Fare]::Send('CamdokSearchWindow', 0x8000 + 25) }
function Point-At($x, $y) { foreach ($i in 6..0) { [void][Fare]::SetCursorPos($x + $i, $y); Start-Sleep -Milliseconds 40 }; Start-Sleep 1 }
function Push-At($x, $y) { Point-At $x $y; [Fare]::Button($true); [Fare]::Button($false); Start-Sleep 1 }
# the light's window, and what Windows says about the pointer
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Isik {
  [StructLayout(LayoutKind.Sequential)] public struct C { public int size, flags; public IntPtr cursor; public int x, y; }
  [StructLayout(LayoutKind.Sequential)] public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] static extern bool GetCursorInfo(ref C c);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, string n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("shell32.dll")] static extern int SHQueryUserNotificationState(out int s);
  public static string Say() {
    var c = new C(); c.size = Marshal.SizeOf(typeof(C)); GetCursorInfo(ref c);
    var h = FindWindow("STATIC", "Camdok light"); R r; GetWindowRect(h, out r); int s; SHQueryUserNotificationState(out s);
    return "isik: fare " + c.x + "," + c.y + " bayrak " + c.flags + " durum " + s + " pencere " + h + " acik " + IsWindowVisible(h) + " " + r.l + "," + r.t + "," + r.r + "," + r.b;
  }
}
"@
if (-not $Oyun) {
Save-Shot '0-once'
Point-At 560 3; [Isik]::Say(); [Isik]::mouse_event(1, 2, 0, 0, [UIntPtr]::Zero); Start-Sleep 1; [Isik]::Say(); Save-Shot '0-isik'; Point-At 700 30; Save-Shot '0-isik-uzak'; Point-At 790 3; Save-Shot '0-isik-centik'
[void][Fare]::SetCursorPos(960, 1000); Start-Sleep 1; Save-Shot '0-isik-sondu'
Open-Cold; Save-Motion '1-ilk-acilis' 3500; Start-Sleep 1; Save-Shot '1-panel'
"kapat $(Switch-Pad)"; Save-Motion '1-kapanis' 900; Start-Sleep 1
"sicak $(Switch-Pad)"; Save-Motion '2-sicak-acilis' 2400; Start-Sleep 1; Save-Shot '2-sicak'
Point-At 960 560; Save-Shot '3-uzerinde'
[Fare]::Wheel(-120); Save-Motion '3-kaydir' 700; [Fare]::Wheel(-120); Start-Sleep 1; Save-Shot '3-kaymis'
foreach ($i in 1..12) { [Fare]::Wheel(-120); Start-Sleep -Milliseconds 40 }; Start-Sleep 1; Save-Shot '3-son'
foreach ($i in 1..14) { [Fare]::Wheel(120); Start-Sleep -Milliseconds 40 }; Start-Sleep 1
Push-At 586 262; Save-Shot '4-tur'; Push-At 586 262
[void][Fare]::SetCursorPos(960, 560); [Fare]::Right(); Start-Sleep 1; Save-Shot '5-menu'
[Windows.Forms.SendKeys]::SendWait('{ESC}'); Start-Sleep 1
[Windows.Forms.SendKeys]::SendWait('not'); Start-Sleep 2; Save-Shot '6-yazi'
"kapat $(Switch-Pad)"; Start-Sleep 6
Get-Process camdok* | ForEach-Object { "kapaninca $($_.Id) $([math]::Round($_.PrivateMemorySize64 / 1MB, 1)) MB" }
# A process started with the list and the icons already on disk.
Open-Cold; Save-Motion '7-soguk-acilis' 2400; Start-Sleep 2; Save-Shot '7-soguk'
"kapat $(Switch-Pad)"; Start-Sleep 2
$ayar = Get-Content "$dizin\config.json" -Raw | ConvertFrom-Json
$ayar.search | Add-Member launchNames $false -Force
[IO.File]::WriteAllText("$dizin\config.json", ($ayar | ConvertTo-Json -Depth 8)); Start-Sleep 4
Open-Cold; Start-Sleep 4; Point-At 960 560; Save-Shot '8-adsiz'; "kapat $(Switch-Pad)"; Start-Sleep 1
# Opened again just as the closed one ends.
foreach ($i in 1..4) { Start-Sleep -Milliseconds (2300 + 250 * $i); Open-Cold; Start-Sleep 3; "yeniden $i kapat $(Switch-Pad)" }
Start-Sleep 7; "kalan surec $(@(Get-Process camdok).Count)"
} else {
# As a game: full screen, no border.
$pencere = "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.FormBorderStyle = 'None'; `$f.WindowState = 'Maximized'; `$f.BackColor = 'DarkGreen'; `$f.Text = 'Oyun'; [void]`$f.ShowDialog()"
$p = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', $pencere
[void][Fare]::SetCursorPos(960, 700); Start-Sleep 6; Save-Shot '9-oyun'
foreach ($i in 6..0) { [void][Fare]::SetCursorPos(960 + $i, 4); Start-Sleep -Milliseconds 20 }
Save-Motion '9-centik-acilis' 1400; Start-Sleep 1; Save-Shot '9-centik-acik'
[void][Fare]::SetCursorPos(960, 800); Save-Motion '9-centik-kapanis' 1200
foreach ($i in 9..0) { [void][Fare]::SetCursorPos(960, $ekran.Height - 1 - $i); Start-Sleep -Milliseconds 40 }; Start-Sleep -Milliseconds 700; Save-Shot '9-cubuk-1'; Start-Sleep 2; Save-Shot '9-cubuk'
[void][Fare]::SetCursorPos(960, 500); Start-Sleep 5; Save-Shot '9-cubuk-gitti'
Stop-Process -Id $p.Id
}
Get-Process camdok* | ForEach-Object { "$($_.Name) $($_.Id) $([math]::Round($_.PrivateMemorySize64 / 1MB, 1)) MB" }
Get-Content "$env:LOCALAPPDATA\Camdok\camdok.log" -Tail 25 -Encoding utf8
Stop-Process -Id $arka.Id
if (-not $Oyun) {
# On the bare desktop, with names again: the picture in the README.
$ayar.search.launchNames = $true
[IO.File]::WriteAllText("$dizin\config.json", ($ayar | ConvertTo-Json -Depth 8))
(New-Object -ComObject Shell.Application).MinimizeAll(); Start-Sleep 4
Point-At 620 3; [Isik]::mouse_event(1, 2, 0, 0, [UIntPtr]::Zero); Start-Sleep 1; Save-Shot '9-isik'
Open-Cold; Start-Sleep 4; Point-At 960 560; Save-Shot '9-vitrin'
}
"cokme sayisi $(@(Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Id = 1000 } -ErrorAction SilentlyContinue | Where-Object Message -match 'camdok').Count)"
