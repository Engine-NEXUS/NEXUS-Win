# 238 — Media is paused while NEXUS listens; the second reading uses whichever language answers (2026-12-10)

## Spotify kept playing into the microphone

Owner: "when I call NEXUS it pauses the video, why doesn't it pause Spotify". The log showed NEXUS pauses media only while it **speaks** (docs/features/211); nothing was paused while it **listened** (the video pause seen was not NEXUS's: no `[MEDIA]` line at wake). So Spotify played into the microphone during commands: with "Husna" playing, "play Kesariya" came out as "play case".

Now (`volume.rs`, `wakeword_oww.rs`, `hotkey.rs`):

* When a command recording really starts (`start_stt_capture_seeded`, after the wake word is verified or the call key pressed; not on rejected wake candidates), other apps' media is paused through the same speech hold (`hold_media_for_listening_now`, volume untouched). Follows the existing "pause media while NEXUS speaks" setting, remembered at the wake points (`note_pause_media_setting`).
* When the recording ends (handed to transcription, or ended without speech), the hold is let go once the reply's speech takes over, or after 6 s at most (`release_listening_soon`), so music does not restart for a moment between question and answer. A cancel lets go at once (`abort_stt_capture`). A media command keeps or resumes as before (`volume::media_command`). The lease watchdog (10 s without heartbeat) is the last safety net.

## Second reading lost to a slow language

The owner's "play Kesariya" at 06:26 UTC: Hindi answered in 0.6 s with "play case area" (English letters, useless), Telugu was slow, and the shared 6 s limit discarded both ("second reading timed out").

Now each reading has its own 5 s limit, and a reading with no Hindi or Telugu letters is ignored (`stt::has_indic_script`). On the same clip: Telugu "ప్లే కేస్రియా" → "ple kesriyaa" → name "kesriyaa" → known name **Kesariya** (566 ms). On the earlier clip → Kesariya (441 ms).

## Checked

Full library suite 4025 passed, 0 failed. Pausing while listening is not yet seen live in the app.
