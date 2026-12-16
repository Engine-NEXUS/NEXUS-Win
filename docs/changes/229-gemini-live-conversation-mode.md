# Change 229: Gemini Live as an optional conversation mode

Date: 2026-12-03. Working tree, not committed. Plan: `docs/features/212-fast-screen-and-gemini-live-plan.md` (Part B);
plan 195 phase C6, brought forward by the owner. **Built and unit-tested only. NOT verified live, nothing was built or run.**

## What changed

With `voiceMode = "live"` a wake word or Ctrl+Space opens one websocket call to Gemini Live (speech in, speech out)
instead of the classic capture. Default is `"classic"`; Live never runs in privacy mode (`localSttOnly`), without a
Gemini key, or during a meeting, and it is never the only path: any failure hangs up, says "Live mode isn't available
right now, sir; using the normal voice." through the normal voice and keeps the classic pipeline until the settings are
saved again.

- `src-tauri/src/gemini_live.rs` (new): message builders and parser, error mapping (`key|quota|network|dropped`),
  the socket session (`run_session`: setup, resumption handle, reconnect on goAway or a dropped socket, 3 tries,
  injectable `Connector`), the mic tap, the call controller, the tool bridge, the `[LIVE]` log line.
- `src-tauri/src/live_player.rs` (new): 24 kHz PCM16 into a rodio sink; echo reference, volume/media lease with
  heartbeat, meeting mute, instant `stop()`; the local cut-in rule (mic RMS >= 0.04 for >= 150 ms while she speaks).
- `wakeword_oww.rs`: while a call is open the post-AEC 80 ms chunk goes to the call and wake detection / STT capture
  are skipped for that chunk (one atomic read when off); the wake fire opens the call. `hotkey.rs`: the call key
  opens or hangs up. `commands.rs`: `read_voice_mode`, `read_live_model`, `read_live_voice`; saving settings clears the
  fallback latch. `tts.rs`: `read_tts_volume` is `pub(crate)`.
- `orchestrator.rs`: a request started by a Live tool call is tagged `source: "live"` on every event, its result text
  goes back to Gemini, streamed/spoken-in-Rust answers and the screen quick/tour paths are skipped for it (the plain
  chain returns text). Frontend `net/orchestrator.ts`: `isLiveSourced` skips speaking ack/result/clarify for those.
- Tools declared to Gemini: `run_nexus_command(text)` (NON_BLOCKING; goes through `process_transcript`, so every
  parser, gate and confirmation still applies; a Confirm/Clarify answers "NEXUS is asking the user to confirm on
  screen") and `look_at_screen(question?)` (Part A capture, 1280 px q80 JPEG sent as realtime video, answer "Screenshot
  sent"). Calls cancelled by `toolCallCancellation` are aborted and not answered.
- Hang-up: same key again, the user says "goodbye" / "stop conversation" / "hang up" (checked on the input
  transcription; she finishes her goodbye first), 60 s with no speech either way, or privacy mode switched on.
- Settings: "Conversation engine" select (Classic / Gemini Live) in the Audio tab, disabled with a reason in privacy
  mode or without a Gemini key. `liveModel` / `liveVoice` are settings.json strings only (no UI).
- The user's words show in the speech pill through `stt:partial`. `stt:transcript` is deliberately never emitted: the
  frontend would run it as a classic turn.

## Model id the owner must confirm

Default `gemini-4-live` (recommended in the AI Studio Live API docs, read 2026-12-03; `gemini-2.5-flash-native-audio-preview-12-2025` and `gemini-3.8-live` also listed), voice `Charon`, API path `v1beta`
(`wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent`).
Live models are previews and change; a docs page read during the work listed newer ids (it named `gemini-4-live` as
recommended), which I could not verify. Confirm the id in AI Studio and set `liveModel` in settings.json if needed.

## Tests

`cargo test --lib gemini_live` (message build/parse for every event kind, rate from mime, base64, error mapping,
reconnect with the resumption handle, retry cap, fatal key/quota, goodbye and idle rules, tap off without a call,
settings defaults, tool bridge marking, a local websocket server round trip), `cargo test --lib live_player` (cut-in
rule), frontend `orchestrator.test.ts` (a live-sourced result is not spoken). See the run results in AGENTS.md.

## Not verified / risks

- Never run against Google: protocol field names follow the brief; the setup may need adjusting to the live service.
- The cut-in depends on the echo canceller keeping her voice out of the mic; if it leaks, 0.04 / 150 ms will cut her
  off. Thresholds are logged on every cut.
- "First audio" in `[LIVE]` is measured from the last input transcription chunk, an approximation of end of speech.
- A Clarify from NEXUS during a live command is reported to Gemini as a confirmation; the classic reply window is not opened.
- Only one `run_nexus_command` runs at a time; a second answers "still busy".
- wss relies on the TLS features already unified into `tokio-tungstenite` by other users of the crate (Deepgram path).

## Cross-check fixes (2026-12-03)

- Default `liveModel` changed to `gemini-4-live`, the model the AI Studio Live API docs recommend (read 2026-12-03). The websocket path (v1beta), setup field names, `NON_BLOCKING` and `scheduling` inside `response` were checked against the same docs. Whether "Charon" is a valid voice for `gemini-4-live` was not confirmed.
- `is_goodbye` was too loose ("how do I say goodbye in French", "hang up the laundry reminder" ended the call). A closing phrase now only counts at the end of the turn, followed by at most three filler words (nexus, now, please, sir, thanks...). Tests added.
- Tests after the fixes: `cargo test --lib -- --test-threads=1` 3951 passed, 0 failed; frontend 1402 passed; ipc, dead-code and turn-end gates pass.

## Live measurements and fixes (2026-12-04, owner's free Gemini key)

Ignored tests in `gemini_live.rs`: `gemini_live_smoke_models_and_voice`, `gemini_live_smoke_screen`, `gemini_live_smoke_screen_tool` (run as in change 228).

- The setup message (tools with `NON_BLOCKING`, transcriptions, compression, resumption) and voice `Charon` are accepted by `gemini-4-live`, `gemini-3.8-live` and `gemini-2.5-flash-native-audio-preview-12-2025`.
- Text question to first audio: `gemini-4-live` 0.50 s (connect 0.15 s, setupComplete 0.85 s), `gemini-3.8-live` 1.54 s, the 2.5 preview 1.33 s. `gemini-4-live` stays the default.
- **Bug fixed: `look_at_screen` never worked.** A screenshot sent as `realtimeInput.video` (1280 or 768 px) ends an empty turn and the question after it is never answered. Tried live in a real tool call: realtime frame (shipped) = filler line only, no description; image as an open clientContent turn before the tool answer = a made-up answer ("your email inbox"); tool answer first, then image + the question as one complete clientContent turn = correct description. Shipped the last: `build_image_turn`, `screenshot_note`, `capture_screen_jpeg`; `Outgoing::Image { b64, note }`. Twice live: tool call 0.4 s, first audio (a short filler) 0.92 s, then a correct description of the screen.
- Tests: unit 18 passed; full lib run 3956 passed, 0 failed. Not yet run as a real voice call in the app (mic, cut-in, goodbye, `run_nexus_command`).
