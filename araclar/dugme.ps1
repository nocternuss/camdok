# Our window buttons over those of several apps, zoomed in.
param([string]$Program = 'camdok', [string]$Cikti = 'ekran', [switch]$Tarayici)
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
  public struct R { public int l, t, r, b; }
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern uint RegisterWindowMessage(string s);
  public static void Changed() { PostMessage((IntPtr)0xffff, RegisterWindowMessage("Camdok.ConfigChanged"), IntPtr.Zero, IntPtr.Zero); }
  public static void Max(bool on) { ShowWindowAsync(GetForegroundWindow(), on ? 3 : 9); }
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
$ayar = @{ language = 'tr'; appearance = 'black'; menuBarAppearance = 'black'; windowButtons = $false; autoHide = $true; weather = $false }
function Save-Settings { [IO.File]::WriteAllText("$dizin\config.json", ($ayar | ConvertTo-Json)); [Fare]::Changed() }
Save-Settings; Start-Process "$Program\camdok.exe"; Start-Sleep 9
# The corner of the front window, four times its size.
function Save-Corner($ad) {
    $r = New-Object Fare+R; [void][Fare]::GetWindowRect([Fare]::GetForegroundWindow(), [ref]$r)
    $sag = [math]::Min($r.r, $ekran.Width) + 6; $ust = [math]::Max($r.t, 0)
    $b = New-Object Drawing.Bitmap 240, 70; $g = [Drawing.Graphics]::FromImage($b)
    $g.CopyFromScreen($sag - 240, $ust, 0, 0, $b.Size); $g.Dispose()
    $k = New-Object Drawing.Bitmap 960, 280; $g = [Drawing.Graphics]::FromImage($k); $g.InterpolationMode = 'NearestNeighbor'
    $g.DrawImage($b, 0, 0, 960, 280); $k.Save((Join-Path $Cikti "$ad.png")); $g.Dispose(); "resim $ad $($r.l) $($r.t) $($r.r) $($r.b)"
}
# The pointer is on the app's own close button when ours come over it.
function Test-App($ad) {
    foreach ($tam in $true, $false) {
        [Fare]::Max($tam); Start-Sleep 1
        $r = New-Object Fare+R; [void][Fare]::GetWindowRect([Fare]::GetForegroundWindow(), [ref]$r)
        $x = [math]::Min($r.r, $ekran.Width) - 26; $y = [math]::Max($r.t, 0) + 14; $e = if ($tam) { 'tam' } else { 'kucuk' }
        foreach ($i in 5..0) { [void][Fare]::SetCursorPos($x + $i, $y); Start-Sleep -Milliseconds 40 }
        Start-Sleep -Milliseconds 400; Save-Corner "$ad-$e-once"
        $script:ayar.windowButtons = $true; Save-Settings; Start-Sleep 2; Save-Corner "$ad-$e-sonra"
        [void][Fare]::SetCursorPos(700, 700); Start-Sleep 1; Save-Corner "$ad-$e-uzak"
        $script:ayar.windowButtons = $false; Save-Settings; Start-Sleep 1
    }
}
# Green goes full screen, the corner brings the buttons back, green again leaves.
function Test-Full($ad) {
    $script:ayar.windowButtons = $true; Save-Settings; [Fare]::Max($true); Start-Sleep 2
    $x = $ekran.Width - 18
    foreach ($adim in 'girdi', 'cikti') {
        foreach ($i in 5..0) { [void][Fare]::SetCursorPos($x - $i, 16); Start-Sleep -Milliseconds 60 }
        Start-Sleep -Milliseconds 500; [Fare]::Button($true); [Fare]::Button($false); Start-Sleep 2
        [void][Fare]::SetCursorPos(700, 700); Start-Sleep 1; Save-Shot "$ad-$adim"
        [void][Fare]::SetCursorPos($x, 14); Start-Sleep 1; Save-Corner "$ad-$adim-kose"
    }
    $script:ayar.windowButtons = $false; Save-Settings
}
if (-not $Tarayici) {
Start-Process notepad; Start-Sleep 3; Test-App 'not'
Start-Process explorer 'C:\Windows'; Start-Sleep 3; Test-App 'gezgin'; Test-Full 'gezgin'
# Only a close button.
$pencere = "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.MinimizeBox = `$false; `$f.MaximizeBox = `$false; `$f.Text = 'Kutu'; `$f.TopMost = `$true; `$f.StartPosition = 'Manual'; `$f.Left = 600; `$f.Top = 300; `$f.Width = 500; [void]`$f.ShowDialog()"
Start-Process powershell -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', $pencere; Start-Sleep 5
[void][Fare]::SetCursorPos(800, 314); [Fare]::Button($true); [Fare]::Button($false); Start-Sleep 1; Test-App 'kutu'
} else {
Start-Process msedge '--no-first-run', '--window-position=300,200', '--window-size=1000,700', 'about:blank'; Start-Sleep 6; Test-App 'edge'; Test-Full 'edge'
Start-Process chrome '--no-first-run', '--no-default-browser-check', '--window-position=300,200', '--window-size=1000,700', 'about:blank'; Start-Sleep 6; Test-App 'chrome'; Test-Full 'chrome'
}
Get-Content "$env:LOCALAPPDATA\Camdok\camdok.log" -Tail 12 -Encoding utf8
