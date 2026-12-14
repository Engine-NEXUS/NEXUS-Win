# 248: Talking over NEXUS pauses its voice instead of only turning it down (2026-12-14)

Source: R3 of `docs/research/voice-duplex/01-how-gemini-chatgpt-listen-and-talk-vs-nexus-2026-12-14.md`
(Gemini `interrupted` / OpenAI `speech_started`: stop the sound first, decide afterwards).

## Change
- `tts.rs`: `pause_for_barge()` / `is_paused_for_barge()` (12 s limit, then the voice plays on). `apply_duck`, which every
  playback loop calls each tick, now pauses the sink (`Sink::pause`) while the pause is in force and plays it on from the
  same sample when it ends. The queue and the speech timeline (`speech_sync`) stay where they are. `duck(false)` ends the
  pause, and every way out of a barge-in already calls it: resume, stop, early stop, a new reply.
- `wakeword_oww.rs`: at an onset, `onset_pauses` decides: pause only when the onset came through the echo canceller
  (AEC output + Silero, already behind its 400 ms warm-up, fix 2); the energy-ratio fallback keeps the old 25 % duck.
  `BARGE_PAUSE` is synced per spoken line from the hidden switch `bargePause` (default on).
- `barge_gate.rs`: `set_render_paused` feeds the canceller silence as the far end and does not consume the reference
  while paused, so the reference stays aligned for when the voice plays on.

## Verify
New tests: pause limit/exit paths and the playback hook (`tts::caption_tests`), `onset_pauses` table; the whole `tts::` module
(46 tests), `barge_gate` and the new onset test pass.

## Not done / not run
- **Not run live.** A false onset (echo, TV, a cough) now causes an audible pause until the transcript says "resume"
  (about 1 s or more after the speech ends), not a quieter voice. Ship it only if the `[AEC]` ERLE lines look healthy and
  `[BARGE]` shows few `resume` outcomes per session; otherwise set `bargePause` to `false`.
- The resume has no shorter timeout (such as 1.5 s without words); the streaming partial of fix 4 stops early only on stop words, it does not resume early.
- A paused voice still counts as speaking (`tts_playing`), so the post-reply tail and wake mute only start after it ends.
