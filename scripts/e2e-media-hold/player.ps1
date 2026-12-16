# Test media source: plays a soft looping tone through Windows.Media.Playback.MediaPlayer, which registers with the
# system media controls exactly like a browser tab or a media app does. Run with: powershell -MTA -File player.ps1
param([string]$Wav = "$env:TEMP\nexus-e2e-tone.wav")
if (-not (Test-Path $Wav)) {
    $rate = 16000; $secs = 4; $n = $rate * $secs
    $ms = New-Object IO.MemoryStream; $w = New-Object IO.BinaryWriter($ms)
    $w.Write([Text.Encoding]::ASCII.GetBytes('RIFF')); $w.Write([int](36 + $n * 2)); $w.Write([Text.Encoding]::ASCII.GetBytes('WAVEfmt '))
    $w.Write([int]16); $w.Write([int16]1); $w.Write([int16]1); $w.Write([int]$rate); $w.Write([int]($rate * 2)); $w.Write([int16]2); $w.Write([int16]16)
    $w.Write([Text.Encoding]::ASCII.GetBytes('data')); $w.Write([int]($n * 2))
    for ($i = 0; $i -lt $n; $i++) { $w.Write([int16](1500 * [Math]::Sin(2 * [Math]::PI * 330 * $i / $rate))) }
    [IO.File]::WriteAllBytes($Wav, $ms.ToArray())
}
[Windows.Media.Playback.MediaPlayer, Windows.Media, ContentType = WindowsRuntime] | Out-Null
[Windows.Media.Core.MediaSource, Windows.Media, ContentType = WindowsRuntime] | Out-Null
$p = New-Object Windows.Media.Playback.MediaPlayer
$p.Source = [Windows.Media.Core.MediaSource]::CreateFromUri([Uri]$Wav)
$p.IsLoopingEnabled = $true
$p.Volume = 0.25
$p.Play()
Write-Output "player started pid $PID"
while ($true) { Start-Sleep -Milliseconds 500 }
