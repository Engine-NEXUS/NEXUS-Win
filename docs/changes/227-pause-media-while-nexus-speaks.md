# Change 227: pause other apps' media while NEXUS speaks

Date: 2026-12-03. Working tree, not committed. Plan: `docs/features/211-pause-media-while-nexus-speaks-plan.md`
(phase 1).

## What changed

When NEXUS speaks while a video or song is playing, it now pauses it, sets the speech volume, speaks, restores the
volume, then plays again only what it paused.

- `src-tauri/src/volume.rs`: the speech volume lease also holds other apps' media through a new `MediaBackend`
  trait. Order: pause → set volume → speak → restore volume → resume. The hold follows the lease lifetime, so it
  inherits the deferred restore (ack → answer is one pause, one resume), barge-in epochs and the heartbeat watchdog
  (a leaked lease also resumes the video). A media-only lease exists, so pausing works with `ttsVolume = 0`. New:
  `acquire_speech_lease`, `ensure_live_speech_lease`, `media_command`. The old `ensure_live_lease` is removed;
  `acquire_volume_lease` stays for the logon hello.
- `src-tauri/src/media_hold.rs` (new): Windows backend on the system media controls
  (`GlobalSystemMediaTransportControlsSessionManager`) on its own worker thread. Pauses only sessions that are
  Playing (never NEXUS's own), remembers them, and resumes only those that are still Paused. Speech waits at most
  400 ms for the pause before raising the volume. No backend on macOS/Linux yet (volume only, as before).
- `src-tauri/src/tts.rs`: all seven speech lease sites use the new lease and the `pauseMediaWhileSpeaking` setting.
- `src-tauri/src/media_player.rs`: before a media voice command runs, NEXUS lets go of its own hold: pause / stop /
  toggle keep the media paused (and a toggle is not sent, since it would start the video again); play / next /
  previous play it again first. Speech then leaves media alone for 8 s, so "play some music" is not paused by its
  own reply.
- Setting `pauseMediaWhileSpeaking` (default on) in `NexusSettings`; switch in Command Hub → Audio → Speech Volume
  and in the Settings window under TTS Volume.
- `Cargo.toml`: `windows` feature `Media_Control`.

## Owner rules added after the first live test

- **You took it over:** a player you press play on while NEXUS talks is forgotten (watched every 250 ms while
  holding): never paused again by that speech, never played or paused by NEXUS afterwards. Fixes "play then pause
  during speech" ending up playing.
- **You moved on:** NEXUS notes the window in front (process + title, so a browser tab switch counts) when it pauses.
  If it changed by the time speech ends, the player that was in front stays paused; background players (music behind
  your editor) still come back. Players whose app id does not name their process (store apps) count as in front.
- `intent_parser.rs`: "pause the video / music", "resume the music", "pause it", "continue the show", "stop the video"
  are media commands now. Before, they went to the AI, which said "Pausing the music now, sir" and did nothing.

## Tests

- Unit: 36 in `volume::` + `media_hold::` (order, ack→answer, barge-in, watchdog, ttsVolume 0, setting off, media
  commands, take-over, window/tab switch, app-id → process); `intent_parser::` media phrases. 399 passed across
  `intent_parser::`, `volume::`, `media_hold::`, `media_player::`, `orchestrator::`.
- End to end against the running contributor build (`scripts/e2e-media-hold/`: a test player registered with the
  Windows media controls, a 100 ms state observer, and a driver that calls NEXUS's own commands over the WebView2
  debug port), **12/12 passed** (2026-12-03): proactive alert, ack + answer (one pause/resume), real question turn,
  already-paused player, setting off, speech volume 0, stop mid-sentence (resumed 1.25 s after), "pause the music",
  "resume the music", you press play during speech, you play then pause during speech, you switch window during
  speech (background player resumes).
- Live by the owner: YouTube in Brave paused and resumed around speech (log `[MEDIA] paused/resumed 'Brave._crx_…'`).

## Not done / known limits

- "Video in front, you switch tab, it stays paused" is unit-tested only; the e2e can't put the test player in front.
- Only YouTube in Brave was tried live; Netflix, Hotstar, Prime Video, Spotify, VLC not yet.
- "pause/resume the music" still sends the single play/pause key: with several players open Windows picks which one
  gets it (pre-existing).
- A player that does not register with the Windows media controls only gets the volume change.
- A long wait between ack and answer (PR analysis) resumes the video in between; phase 2 (hold for the whole turn,
  and pause on wake) is not built.
- Linux MPRIS backend not built.
