# Shows "Örnek Şarkı" in the Windows media controls. What is really played is
# only a tone, where there is something to play it on.
Add-Type -AssemblyName System.Drawing, System.Runtime.WindowsRuntime
[void][Windows.Media.Playback.MediaPlayer, Windows.Media.Playback, ContentType = WindowsRuntime]
[void][Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
[void][Windows.Storage.Streams.RandomAccessStreamReference, Windows.Storage.Streams, ContentType = WindowsRuntime]

$kapak = "$env:TEMP\kapak.png"
$b = New-Object Drawing.Bitmap 400, 400
$g = [Drawing.Graphics]::FromImage($b)
$f = New-Object Drawing.Drawing2D.LinearGradientBrush ([Drawing.Point]::new(0, 0)), ([Drawing.Point]::new(400, 400)), ([Drawing.Color]::FromArgb(127, 156, 134)), ([Drawing.Color]::FromArgb(15, 21, 18))
$g.FillRectangle($f, 0, 0, 400, 400); $b.Save($kapak); $g.Dispose(); $b.Dispose()
$bekle = [WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | Select-Object -First 1
$dosya = $bekle.MakeGenericMethod([Windows.Storage.StorageFile]).Invoke($null, @([Windows.Storage.StorageFile]::GetFileFromPathAsync($kapak))).Result

$c = [Windows.Media.Playback.MediaPlayer]::new()
$c.CommandManager.IsEnabled = $false
$k = $c.SystemMediaTransportControls
$k.IsEnabled = $true; $k.IsPlayEnabled = $true; $k.IsPauseEnabled = $true; $k.IsNextEnabled = $true; $k.IsPreviousEnabled = $true
$u = $k.DisplayUpdater; $u.Type = 'Music'
$u.MusicProperties.Title = "$([char]0xD6)rnek $([char]0x15E)ark$([char]0x131)"; $u.MusicProperties.Artist = "Sanat$([char]0xE7)$([char]0x131)"
$u.Thumbnail = [Windows.Storage.Streams.RandomAccessStreamReference]::CreateFromFile($dosya)
$u.Update()
$k.PlaybackStatus = 'Playing'
$z = [Windows.Media.SystemMediaTransportControlsTimelineProperties, Windows.Media, ContentType = WindowsRuntime]::new()
$z.StartTime = 0; $z.MinSeekTime = 0; $z.Position = [TimeSpan]::FromSeconds(222); $z.EndTime = [TimeSpan]::FromSeconds(278); $z.MaxSeekTime = $z.EndTime
$k.UpdateTimelineProperties($z)
# A quiet 1 kHz tone, over and over, so that there is a player in the mixer.
Add-Type -TypeDefinition @'
using System.IO; public static class Ton { public static System.Media.SoundPlayer Cal() { int n = 48000 * 5; var m = new MemoryStream(); var w = new BinaryWriter(m); w.Write(new char[] {'R','I','F','F'}); w.Write(36 + n * 2); w.Write(new char[] {'W','A','V','E','f','m','t',' '}); w.Write(16); w.Write((short)1); w.Write((short)1); w.Write(48000); w.Write(96000); w.Write((short)2); w.Write((short)16); w.Write(new char[] {'d','a','t','a'}); w.Write(n * 2); for (int i = 0; i < n; i++) w.Write((short)(650 * System.Math.Sin(2 * System.Math.PI * i / 48))); m.Position = 0; var s = new System.Media.SoundPlayer(m); s.PlayLooping(); return s; } }
'@
try { $ton = [Ton]::Cal() } catch { "ton yok: $_" }
'caliyor'
# Stops while this file is there.
$dur = "$env:TEMP\calar-dur"; Remove-Item $dur -ErrorAction SilentlyContinue
foreach ($i in 1..1150) {
    $k.PlaybackStatus = if (Test-Path $dur) { 'Paused' } else { 'Playing' }
    Start-Sleep -Milliseconds 200
}
