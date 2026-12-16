# One-shot: pause or play the media sessions whose app id matches -Match (the test player by default). Run with -MTA.
param([ValidateSet('pause', 'play', 'list')][string]$Action, [string]$Match = 'powershell')
. "$PSScriptRoot\winrt.ps1"
$m = Get-MediaManager
foreach ($s in $m.GetSessions()) {
    $id = $s.SourceAppUserModelId
    if ($Action -eq 'list') { "$id|$($s.GetPlaybackInfo().PlaybackStatus)"; continue }
    if ($id -notmatch $Match) { continue }
    if ($Action -eq 'pause') { $r = Await-Op ($s.TryPauseAsync()) ([bool]) } else { $r = Await-Op ($s.TryPlayAsync()) ([bool]) }
    "$Action $id -> $r"
}
