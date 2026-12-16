# Writes "epoch_ms|app_id|status" for every system media session every 100 ms. Run with -MTA.
param([string]$Out)
. "$PSScriptRoot\winrt.ps1"
$m = Get-MediaManager
if (-not $m) { "ERROR no media manager" | Out-File $Out; exit 1 }
while ($true) {
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    $lines = foreach ($s in $m.GetSessions()) {
        try { "$now|$($s.SourceAppUserModelId)|$($s.GetPlaybackInfo().PlaybackStatus)" } catch { }
    }
    if ($lines) { Add-Content -Path $Out -Value $lines }
    Start-Sleep -Milliseconds 100
}
