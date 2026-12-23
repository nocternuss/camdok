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
  public static void Nudge() { mouse_event(1, 0, 1, 0, IntPtr.Zero); }
  public static void Changed() { PostMessage((IntPtr)0xffff, RegisterWindowMessage("Camdok.ConfigChanged"), IntPtr.Zero, IntPtr.Zero); }
  public static void Max(bool on) { ShowWindowAsync(GetForegroundWindow(), on ? 3 : 9); }
  public static void Right() { mouse_event(8, 0, 0, 0, IntPtr.Zero); mouse_event(16, 0, 0, 0, IntPtr.Zero); }
  public static bool Forward(string t) { return ShowWindowAsync(FindWindow(null, t), 9); }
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
$ayar = @{ language = 'tr'; appearance = 'black'; menuBarAppearance = 'black'; windowButtons = $false; autoHide = $true; weather = $false; menuBarNotchOnly = $true; menuBarNotchPanel = $true; menuBarIslandHoverExpand = $true }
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
# Stands in for Discord full screen: its toolkit's window class, no border, and
# its own three buttons drawn in the corner.
Add-Type -OutputType WindowsApplication -OutputAssembly "$env:LOCALAPPDATA\Temp\discord.exe" -ReferencedAssemblies System.Drawing, System.Windows.Forms -TypeDefinition @'
using System; using System.Drawing; using System.Runtime.InteropServices; using System.Windows.Forms;
static class Sahte {
  delegate IntPtr Proc(IntPtr h, uint m, IntPtr w, IntPtr l);
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct C { public uint style; public Proc proc; public int a, b; public IntPtr inst, icon, cursor, brush; public string menu, name; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern ushort RegisterClassW(ref C c);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateWindowExW(uint ex, string c, string t, uint s, int x, int y, int w, int h, IntPtr p, IntPtr m, IntPtr i, IntPtr l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr DefWindowProcW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern int SetWindowLongW(IntPtr h, int i, int v);
  struct RECT { public int l, t, r, b; }
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int g, uint f);
  [DllImport("user32.dll")] static extern short GetKeyState(int k);
  static void Say(string s) { System.IO.File.AppendAllText(System.IO.Path.Combine(System.IO.Path.GetTempPath(), "sahte.txt"), s + "\r\n"); }
  static bool full = true;
  static void Fill(IntPtr h, bool on) {
    var b = Screen.PrimaryScreen.Bounds; full = on; SetWindowLongW(h, -16, on ? 0x14000000 : 0x14cf0000);
    if (on) SetWindowPos(h, IntPtr.Zero, 0, 0, b.Width, b.Height, 0x24); else SetWindowPos(h, IntPtr.Zero, 200, 120, 1300, 800, 0x24);
  }
  static Proc keep = Go;
  static IntPtr Go(IntPtr h, uint m, IntPtr w, IntPtr l) {
    if (m == 0x100 && (int)w == 0x7A) { Fill(h, !full); Say("F11 tam=" + full); return IntPtr.Zero; }
    if (m == 0x100 && (int)w > 0x40 && (int)w < 0x5B) { Say("tus " + (char)(int)w + " ctrl=" + (GetKeyState(0x11) < 0) + " shift=" + (GetKeyState(0x10) < 0)); return IntPtr.Zero; }
    if (m == 0x112) Say("komut " + ((int)w & 0xFFF0).ToString("x"));
    if (m == 0xA1) Say("yerli dugme " + (int)w);
    if (m == 0x10) { Say("WM_CLOSE"); return IntPtr.Zero; }
    if (m == 5) Say("boyut " + ((int)w == 1 ? "kucuk" : (int)w == 2 ? "buyuk" : "normal"));
    if (m == 0x14) {
      using (var g = Graphics.FromHdc(w)) {
        RECT q; GetClientRect(h, out q); int r = q.r;
        g.Clear(Color.FromArgb(49, 51, 56)); g.FillRectangle(new SolidBrush(Color.FromArgb(30, 31, 34)), 0, 0, r, 33);
        var p = Pens.White; g.DrawLine(p, r - 96, 16, r - 86, 16); g.DrawRectangle(p, r - 59, 11, 10, 10); g.DrawLine(p, r - 23, 11, r - 13, 21); g.DrawLine(p, r - 13, 11, r - 23, 21);
      }
      return (IntPtr)1;
    }
    if (m == 2) Application.Exit();
    return DefWindowProcW(h, m, w, l);
  }
  static void Main() {
    var c = new C { proc = keep, name = "Zed::Window" }; RegisterClassW(ref c); var b = Screen.PrimaryScreen.Bounds;
    var h = CreateWindowExW(0x40000, "Zed::Window", "Sahte", 0x14000000, 0, 0, b.Width, b.Height, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
    SetWindowLongW(h, -16, 0x14000000); SetWindowPos(h, IntPtr.Zero, 0, 0, b.Width, b.Height, 0x24);
    SetForegroundWindow(h); Application.Run();
  }
}
'@
$ayar.windowButtons = $true; Save-Settings
$sahte = Start-Process "$env:LOCALAPPDATA\Temp\discord.exe" -PassThru; Start-Sleep 3
[void][Fare]::SetCursorPos(900, 500); [Fare]::Button($true); [Fare]::Button($false); Start-Sleep 3; Save-Corner 'discord-tam'; Save-Shot 'discord-tam-ekran'
[void][Fare]::SetCursorPos($ekran.Width - 40, 16); Start-Sleep 1; Save-Corner 'discord-tam-uzerinde'
# The notch from the top and the bar from the bottom, over the full screen.
foreach ($i in 6..0) { [void][Fare]::SetCursorPos(960 + $i, 1 + $i); Start-Sleep -Milliseconds 40 }; Start-Sleep 1; Save-Shot 'discord-centik'
[void][Fare]::SetCursorPos(960, 600); Start-Sleep 2
foreach ($i in 9..0) { [void][Fare]::SetCursorPos(960, $ekran.Height - 1 - $i); [Fare]::Nudge(); Start-Sleep -Milliseconds 40 }; Start-Sleep -Milliseconds 500; Save-Shot 'discord-cubuk-1'; Start-Sleep 2; Save-Shot 'discord-cubuk'; Get-Content "$env:LOCALAPPDATA\Camdok\camdok.log" -Tail 8 -Encoding utf8
[void][Fare]::SetCursorPos(960, 500); Start-Sleep 5; Save-Shot 'discord-cubuk-gitti'
# Each button once, full screen and as a window; what the app heard is told.
function Click-At($x, $y) { foreach ($i in 5..0) { [void][Fare]::SetCursorPos($x - $i, $y); Start-Sleep -Milliseconds 40 }; Start-Sleep -Milliseconds 400; [Fare]::Button($true); [Fare]::Button($false); Start-Sleep 2 }
$sag = $ekran.Width
function Say-Heard { "duydu: $((Get-Content "$env:TEMP\sahte.txt") -join ' | ')"; Clear-Content "$env:TEMP\sahte.txt" }
"-- tam ekran: sari"; Say-Heard; Click-At ($sag - 39) 16; Say-Heard; Save-Shot 'discord-tam-kucuk'; [void][Fare]::Forward("Sahte"); Start-Sleep 2; Say-Heard
"-- tam ekran: kirmizi"; Click-At ($sag - 60) 16
"-- tam ekran: yesil"; Click-At ($sag - 18) 16; [void][Fare]::SetCursorPos(900, 700); Start-Sleep 1; Say-Heard; Save-Shot 'discord-pencere'
"-- pencere: kirmizi"; $r = New-Object Fare+R; [void][Fare]::GetWindowRect([Fare]::GetForegroundWindow(), [ref]$r); "$($r.l) $($r.t) $($r.r) $($r.b)"
Click-At ($r.r - 68) ($r.t + 16)
"-- pencere: yesil iki kez"; Click-At ($r.r - 26) ($r.t + 16); Save-Shot 'discord-buyuk'; Click-At ($sag - 18) 16; "-- gorevler"
foreach ($i in 9..0) { [void][Fare]::SetCursorPos(960, $ekran.Height - 1 - $i); [Fare]::Nudge(); Start-Sleep -Milliseconds 40 }; Start-Sleep 2; Save-Shot 'discord-pencere-cubuk'; [void][Fare]::SetCursorPos(900, 500)
# The mute task of a jump list, through the program that opens it.
$kisa = "$env:TEMP\gorev.lnk"; $k = (New-Object -ComObject WScript.Shell).CreateShortcut($kisa); $k.TargetPath = $sahte.Path
Start-Process notepad; Start-Sleep 3
function Send-Task($is) {
    $k.Arguments = "--jump-task $is"; $k.Save()
    $istek = @{ operation = 'open_jump'; program = $sahte.Path; target = @{ kind = 'link'; stream = [int[]][IO.File]::ReadAllBytes($kisa) } } | ConvertTo-Json -Depth 4 -Compress
    [IO.File]::WriteAllText("$env:TEMP\istek.json", $istek)
    $q = Start-Process "$Program\camdok.exe" '--shell-worker' -RedirectStandardInput "$env:TEMP\istek.json" -PassThru; "gorev $is : $($q.WaitForExit(15000))"; Start-Sleep 1; "ondeki $((Get-Process | Where-Object MainWindowHandle -eq ([Fare]::GetForegroundWindow())).Name)"
}
$o = (Get-Process | Where-Object MainWindowTitle -match "Notepad")[0]; $kab = New-Object -ComObject WScript.Shell; "not onde: $($kab.AppActivate($o.Id))"; Start-Sleep 1; Save-Shot 'discord-gorev-once'; Send-Task 'mute'; Send-Task 'deafen'; Save-Shot 'discord-gorev'
"-- pencere: sari"; Get-Process notepad | Stop-Process; Start-Sleep 1; [void]$kab.AppActivate('Sahte'); Save-Shot 'discord-kucuk-hemen'; Start-Sleep 2; Say-Heard; Save-Shot 'discord-kucuk-once'; Click-At ($r.r - 47) ($r.t + 16); Say-Heard; Save-Shot 'discord-kucuk'
"-- kucukken gorev"; Send-Task 'mute'; Save-Shot 'discord-kucuk-gorev'
Say-Heard; "discord sayisi: $(@(Get-Process discord).Count)"
Get-Process notepad -ErrorAction SilentlyContinue | Stop-Process
Stop-Process -Id $sahte.Id; $sahte = Start-Process "$env:LOCALAPPDATA\Temp\discord.exe" -PassThru; Start-Sleep 3
# The song starts, stops and starts: light runs around the screen.
$calar = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "$PSScriptRoot\calar.ps1"
Start-Sleep 12; New-Item "$env:TEMP\calar-dur" -ItemType File -Force | Out-Null
Save-Motion 'dalga-dur' 2200
Start-Sleep 3; Remove-Item "$env:TEMP\calar-dur"
Save-Motion 'dalga-basla' 2200; Start-Sleep 2; New-Item "$env:TEMP\calar-dur" -ItemType File -Force | Out-Null; foreach ($i in 1..5) { Save-Shot "dalga-$i" }
Stop-Process -Id $calar.Id
# The pointer at the side.
foreach ($i in 9..0) { [void][Fare]::SetCursorPos($i, 400 + $i); [Fare]::Nudge(); Start-Sleep -Milliseconds 40 }
Start-Sleep 1; Save-Shot 'isik-sol'
foreach ($i in 9..0) { [void][Fare]::SetCursorPos($ekran.Width - 1 - $i, 600 + $i); [Fare]::Nudge(); Start-Sleep -Milliseconds 40 }
Start-Sleep 1; Save-Shot 'isik-sag'
Stop-Process -Id $sahte.Id
Start-Process (Get-Process camdok | Select-Object -First 1).Path '--quit' -Wait; Start-Sleep 5
"cikis: kalan $(@(Get-Process camdok -ErrorAction SilentlyContinue).Count) cokme $(@(Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Id = 1000 } -ErrorAction SilentlyContinue | Where-Object Message -match 'camdok').Count)"
} else {
Start-Process msedge '--no-first-run', '--window-position=300,200', '--window-size=1000,700', 'about:blank'; Start-Sleep 6; Test-App 'edge'; Test-Full 'edge'
Start-Process chrome '--no-first-run', '--no-default-browser-check', '--window-position=300,200', '--window-size=1000,700', 'about:blank'; Start-Sleep 6; Test-App 'chrome'; Test-Full 'chrome'
}
Get-Content "$env:LOCALAPPDATA\Camdok\camdok.log" -Tail 12 -Encoding utf8
