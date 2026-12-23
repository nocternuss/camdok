# Shows "Örnek Şarkı" in the Windows media controls. Nothing is really played,
# as a build machine has no sound device.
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
'caliyor'
# Stops while this file is there.
$dur = "$env:TEMP\calar-dur"; Remove-Item $dur -ErrorAction SilentlyContinue
foreach ($i in 1..1150) {
    $k.PlaybackStatus = if (Test-Path $dur) { 'Paused' } else { 'Playing' }
    Start-Sleep -Milliseconds 200
}
