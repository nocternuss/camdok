# Plays silence as "Örnek Şarkı", so the media controls have something to show.
$wav = "$env:TEMP\sessiz.wav"
$sure = 240; $hiz = 8000; $boy = $sure * $hiz
$w = New-Object IO.BinaryWriter ([IO.File]::Create($wav))
$w.Write([Text.Encoding]::ASCII.GetBytes('RIFF')); $w.Write([int](36 + $boy)); $w.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt '))
$w.Write([int]16); $w.Write([int16]1); $w.Write([int16]1); $w.Write([int]$hiz); $w.Write([int]$hiz); $w.Write([int16]1); $w.Write([int16]8)
$w.Write([Text.Encoding]::ASCII.GetBytes('data')); $w.Write([int]$boy)
$s = New-Object byte[] $boy; for ($i = 0; $i -lt 16; $i++) { $s[$i] = 128 }
$n = 16; while ($n -lt $boy) { $k = [Math]::Min($n, $boy - $n); [Array]::Copy($s, 0, $s, $n, $k); $n += $k }
$w.Write($s); $w.Close()

[void][Windows.Media.Playback.MediaPlayer, Windows.Media.Playback, ContentType = WindowsRuntime]
[void][Windows.Media.Core.MediaSource, Windows.Media.Core, ContentType = WindowsRuntime]
[void][Windows.Media.Playback.MediaPlaybackItem, Windows.Media.Playback, ContentType = WindowsRuntime]
$parca = [Windows.Media.Playback.MediaPlaybackItem]::new([Windows.Media.Core.MediaSource]::CreateFromUri([Uri]$wav))
$b = $parca.GetDisplayProperties(); $b.Type = 'Music'
$b.MusicProperties.Title = "$([char]0xD6)rnek $([char]0x15E)ark$([char]0x131)"; $b.MusicProperties.Artist = "Sanat$([char]0xE7)$([char]0x131)"
$parca.ApplyDisplayProperties($b)
$c = [Windows.Media.Playback.MediaPlayer]::new(); $c.Source = $parca; $c.Play()
Start-Sleep 230
