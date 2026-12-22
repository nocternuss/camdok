# Launchpad over a full screen app: its pages, and how it and the dock come
# and go, frame by frame.
param([string]$Program = 'camdok', [string]$Cikti = 'ekran')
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
    dockAutoHideSpeed = 'normal'
    search = @{ enabled = $true; onDemand = $false; style = 'launchpad'; hotkey = 'Win+S' }
} | ConvertTo-Json | Set-Content "$dizin\config.json" -Encoding utf8
Start-Process "$Program\camdok.exe"
Start-Sleep 12
# A plain full screen window, as a game has.
$oyun = "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.FormBorderStyle = 'None'; `$f.WindowState = 'Maximized'; `$f.BackColor = 'DarkGreen'; `$f.Text = 'Oyun'; [void]`$f.ShowDialog()"
$p = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', $oyun
[void][Fare]::SetCursorPos(960, 600)
Start-Sleep 6; Save-Shot '1-oyun'
# Windows opened and closed over the game get their card too.
foreach ($ad in 'notepad', 'charmap') {
    $w = Start-Process $ad -PassThru; Save-Motion "1-$ad-acilis" 2200; Start-Sleep 1
    [void]$w.CloseMainWindow(); Save-Motion "1-$ad-kapanis"; Start-Sleep 2
}
foreach ($kez in 1, 2) {
    "ac $kez $([Fare]::Send('CamdokSearchWindow', 0x8000 + 25))"; Save-Motion "2-acilis-$kez"
    Start-Sleep 1; Save-Shot "3-launchpad-$kez"
    "kapat $kez $([Fare]::Send('CamdokSearchWindow', 0x8000 + 25))"; Save-Motion "4-kapanis-$kez"
    Start-Sleep 1
}
# Reopened while it is still going, the dock has to come back too.
[void][Fare]::Send('CamdokSearchWindow', 0x8000 + 25); Start-Sleep 2
[void][Fare]::Send('CamdokSearchWindow', 0x8000 + 25); Start-Sleep -Milliseconds 60
[void][Fare]::Send('CamdokSearchWindow', 0x8000 + 25); Start-Sleep 2; Save-Shot '5-yeniden'
[void][Fare]::Send('CamdokSearchWindow', 0x8000 + 25); Start-Sleep 2
[void][Fare]::Send('CamdokSearchWindow', 0x8000 + 25); Start-Sleep 2; [Windows.Forms.SendKeys]::SendWait('{PGDN}{PGDN}{PGDN}'); Start-Sleep 2; Save-Shot '6-son-sayfa'
[void][Fare]::Send('CamdokSearchWindow', 0x8000 + 25); Start-Sleep 1
Stop-Process -Id $p.Id; Start-Sleep 5; Save-Shot '7-oyun-bitti'
# Without the names, in Launchpad and then over the dock.
$ayar = Get-Content "$dizin\config.json" -Raw | ConvertFrom-Json
$ayar.search | Add-Member launchNames $false -Force
[IO.File]::WriteAllText("$dizin\config.json", ($ayar | ConvertTo-Json -Depth 8)); Start-Sleep 3
[void][Fare]::Send('CamdokSearchWindow', 0x8000 + 25); Start-Sleep 2; Save-Shot '8-adsiz'
[void][Fare]::Send('CamdokSearchWindow', 0x8000 + 25); Start-Sleep 1
# Round icons, as on a watch; then with the pointer on one, and a held one.
$ayar.search | Add-Member launchShape 'watch' -Force
[IO.File]::WriteAllText("$dizin\config.json", ($ayar | ConvertTo-Json -Depth 8)); Start-Sleep 3
[void][Fare]::Send('CamdokSearchWindow', 0x8000 + 25); Save-Motion '8-saat-acilis'; Start-Sleep 3; Save-Shot '8-saat'
foreach ($i in 6..0) { [void][Fare]::SetCursorPos(960 + $i, 400); Start-Sleep -Milliseconds 40 }; Start-Sleep 1; Save-Shot '8-saat-uzerinde'
[Windows.Forms.SendKeys]::SendWait('{PGDN}'); Start-Sleep 2; Save-Shot '8-saat-sayfa-2'
[void][Fare]::Send('CamdokSearchWindow', 0x8000 + 25); Start-Sleep 6
Get-Process camdok* | ForEach-Object { "saat $($_.Id) $([math]::Round($_.PrivateMemorySize64 / 1MB, 1)) MB" }
function Move-Over($x) { foreach ($i in 6..0) { [void][Fare]::SetCursorPos($x + $i, 1035); Start-Sleep -Milliseconds 40 }; Start-Sleep 1 }
Move-Over 900; Save-Shot '9-cubuk-adli'
$ayar | Add-Member dockLabels $false -Force
[IO.File]::WriteAllText("$dizin\config.json", ($ayar | ConvertTo-Json -Depth 8)); [void][Fare]::SetCursorPos(960, 600); Start-Sleep 3
Move-Over 900; Save-Shot '9-cubuk-adsiz'
Get-Process camdok* | ForEach-Object { "$($_.Name) $($_.Id) $([math]::Round($_.PrivateMemorySize64 / 1MB, 1)) MB" }
Get-Content "$env:LOCALAPPDATA\Camdok\camdok.log" -Tail 20 -Encoding utf8
