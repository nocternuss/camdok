# The glass launcher: what it looks like over a bright window, how it scrolls,
# and how much memory it takes open and closed.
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
  [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, int d, IntPtr e);
  public static void Wheel(int d) { mouse_event(0x800, 0, 0, d, IntPtr.Zero); }
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  public static bool Send(string c, uint m) { return PostMessage(FindWindow(c, null), m, IntPtr.Zero, IntPtr.Zero); }
}
'@
Add-Type @'
using System; using System.Collections.Generic; using System.Text; using System.Runtime.InteropServices;
public static class Bellek {
  [StructLayout(LayoutKind.Sequential)] struct M { public IntPtr b, ab; public uint ap, x; public IntPtr s; public uint st, p, t, y; }
  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint a, bool i, int p);
  [DllImport("kernel32.dll")] static extern IntPtr VirtualQueryEx(IntPtr h, IntPtr a, out M m, IntPtr l);
  public static string Tell(int pid) {
    IntPtr h = OpenProcess(0x400, false, pid); long a = 0; M m; var g = new SortedDictionary<long, long>(); var n = new SortedDictionary<long,int>(); long all = 0;
    while (VirtualQueryEx(h, (IntPtr)a, out m, (IntPtr)Marshal.SizeOf(typeof(M))) != IntPtr.Zero) {
      long s = (long)m.s; if (m.st == 0x1000 && m.t == 0x20000) { long k = s / 1024; if (k < 64) k = 0; long v; g.TryGetValue(k, out v); g[k] = v + s; int c; n.TryGetValue(k, out c); n[k] = c + 1; all += s; }
      a = (long)m.b + s; if (a <= 0) break; }
    var o = new List<KeyValuePair<long,long>>(g); o.Sort((x, y) => y.Value.CompareTo(x.Value)); var b = new StringBuilder("toplam " + all / 1048576 + " MB;");
    for (int i = 0; i < o.Count && i < 22; i++) b.Append(" " + o[i].Key + "KB x" + n[o[i].Key] + "=" + o[i].Value / 1048576 + "MB;");
    return b.ToString(); }
}
'@
[void][Fare]::SetProcessDPIAware(); [void][Fare]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 3)
$ekran = [Windows.Forms.Screen]::PrimaryScreen.Bounds
function Save-Shot($ad) {
    $b = New-Object Drawing.Bitmap $ekran.Width, $ekran.Height; $g = [Drawing.Graphics]::FromImage($b)
    $g.CopyFromScreen(0, 0, 0, 0, $b.Size); $b.Save((Join-Path $Cikti "$ad.png")); $g.Dispose(); $b.Dispose(); "resim $ad"
}
# A hundred programs, each with its own picture.
$menu = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs"; $kabuk = New-Object -ComObject WScript.Shell; $n = 0
foreach ($exe in Get-ChildItem "$env:WINDIR\System32\*.exe" | Where-Object { $_.Length -gt 60KB } | Select-Object -First 100) {
    $k = $kabuk.CreateShortcut("$menu\Uygulama $n $($exe.BaseName).lnk"); $k.TargetPath = $exe.FullName; $k.IconLocation = "$env:WINDIR\System32\shell32.dll,$n"; $k.Save(); $n++
}
$dizin = "$env:APPDATA\Camdok"; New-Item -ItemType Directory -Force $dizin | Out-Null
$ayar = @{ language = 'tr'; appearance = 'black'; menuBarAppearance = 'black'; autoHide = $true; weather = $false
    search = @{ enabled = $true; onDemand = $false; style = 'launchpad'; launchShape = 'glass'; hotkey = 'Win+S' } }
[IO.File]::WriteAllText("$dizin\config.json", ($ayar | ConvertTo-Json -Depth 5))
Start-Process "$Program\camdok.exe"; Start-Sleep 14
$isci = (Get-CimInstance Win32_Process | Where-Object CommandLine -match 'search-worker').ProcessId
function Tell($ad) { $p = Get-Process -Id $isci; "$ad ozel $([math]::Round($p.PrivateMemorySize64 / 1MB, 1)) MB islemci $([math]::Round($p.TotalProcessorTime.TotalMilliseconds)) ms" }
function Toggle { [void][Fare]::Send('CamdokSearchWindow', 0x8000 + 25) }
$beyaz = "Add-Type -AssemblyName System.Windows.Forms; `$f = New-Object Windows.Forms.Form; `$f.WindowState = 'Maximized'; `$f.BackColor = 'White'; `$f.Text = 'Beyaz'; `$l = New-Object Windows.Forms.Label; `$l.Dock = 'Fill'; `$l.Font = New-Object Drawing.Font 'Arial', 28; `$l.Text = ('Arkadaki yazi ' * 200); `$f.Controls.Add(`$l); [void]`$f.ShowDialog()"
$p = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', $beyaz; Start-Sleep 5
[void][Fare]::SetCursorPos(100, 900)
Tell 'kapali'
Toggle; Start-Sleep 2; Tell 'acik-2s'; Save-Shot 'g-acik'; Start-Sleep 8; Tell 'acik-10s'; [Bellek]::Tell($isci)
# The pointer moves over the apps, a turn of the wheel after each step.
foreach ($i in 0..60) { [void][Fare]::SetCursorPos(620 + ($i * 37) % 680, 420 + ($i * 53) % 320); Start-Sleep -Milliseconds 25 }
Tell 'fare-gezdi'; Start-Sleep 1; Save-Shot 'g-uzerinde'
foreach ($i in 1..12) { [Fare]::Wheel($(if ($i -le 6) { -120 } else { 120 })); Start-Sleep -Milliseconds 120; [void][Fare]::SetCursorPos(700 + $i * 9, 600) }
Tell 'kaydi'; [Fare]::Wheel(-120); [Fare]::Wheel(-120); Start-Sleep -Milliseconds 260; Save-Shot 'g-kaydi-260ms'; Start-Sleep 1; Save-Shot 'g-kaydi'
[Windows.Forms.SendKeys]::SendWait('not'); Start-Sleep 2; Save-Shot 'g-arama'; Tell 'arama'
[Windows.Forms.SendKeys]::SendWait('{BACKSPACE}{BACKSPACE}{BACKSPACE}'); Start-Sleep 2; Save-Shot 'g-arama-sonra'
Toggle; Start-Sleep 8; Tell 'kapandi'; [Bellek]::Tell($isci)
Toggle; Start-Sleep 2; Save-Shot 'g-yeniden'; Tell 'yeniden'; Toggle; Start-Sleep 2
# Opened and closed again and again: what stays each time after it has rested.
foreach ($i in 1..3) { Toggle; Start-Sleep -Milliseconds 1500; Toggle; Start-Sleep 5; Tell "tur-$i" }
[Bellek]::Tell($isci)
# Unused for a minute it starts over, and the next opening has to be as good.
$eski = $isci; foreach ($i in 1..90) { $isci = (Get-CimInstance Win32_Process | Where-Object CommandLine -match 'search-worker').ProcessId; if ($isci -and @($isci).Count -eq 1 -and $isci -ne $eski) { break }; Start-Sleep 1 }
"yenilendi $($isci -ne $eski) sure $i sn"; Start-Sleep 15; Tell 'yenilenince'; Toggle; foreach ($i in 1..12) { Start-Sleep -Milliseconds 250; Tell "yenilenince-acik-$i" }; Save-Shot 'g-yenilenince'; Toggle; Start-Sleep 5; Tell 'yenilenince-kapali'
Stop-Process -Id $p.Id
"cokme $(@(Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Id = 1000 } -ErrorAction SilentlyContinue | Where-Object Message -match 'camdok').Count)"
Get-Content "$env:LOCALAPPDATA\Camdok\camdok.log" -Tail 12 -Encoding utf8
