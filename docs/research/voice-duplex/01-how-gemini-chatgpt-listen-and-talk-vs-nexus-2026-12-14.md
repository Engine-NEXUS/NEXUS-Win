# How Gemini Live and ChatGPT voice listen while they talk, and where NEXUS stands (2026-12-14)

Research only. No code was changed, nothing was built or run. Every claim is tagged:
**[code]** = read in this repository (file:line at the time of writing), **[source: URL]** = primary documentation,
**[inference]** = my reasoning, not measured. "Measured" numbers are only those already recorded in change records.

Builds on, and does not repeat: `docs/features/195-natural-conversation-and-interruption-plan.md` (plan C0–C6),
`docs/features/212-fast-screen-and-gemini-live-plan.md`, changes 202, 203, 229, and the AGENTS.md entries
"Answering NEXUS's question", "Natural conversation plan", "Gemini Live conversation mode".

**Important correction to plan 195 §3:** that table says echo cancellation is "❌ missing" and Silero VAD is "default
off". Both are out of date. A WebRTC AEC3 canceller (`sonora` 0.3.0) now exists in `src-tauri/src/barge_gate.rs:47-200`
[code] (commit a91e690 "barge-in echo canceller"), and `vadSilero` and `smartTurn` both default to **true**
(`commands.rs:3217-3226`) [code]. `edgeAudioStream` defaults true (`commands.rs:3281`), `streamAnswers` false
(`commands.rs:3235`) [code].

---

## Part 1. How NEXUS does one turn today

### 1.1 The mic is always open (physically)

- One cpal input stream runs all the time; every 80 ms chunk (1280 samples at 16 kHz) goes through one callback in
  `wakeword_oww.rs` [code]. The mic is never closed while NEXUS speaks. What changes is *what the chunk is used for*.
- If a Gemini Live call is open, the chunk is first run through AEC (`barge_gate::aec_process_chunk`) and sent to the
  call; nothing else runs on it (`wakeword_oww.rs:1659-1667`) [code].
- If an STT capture is open, the chunk is appended to `STT_CAPTURE_BUFFER`, fed to live captions, scored by a VAD and the
  endpointer, and wake detection is skipped (`wakeword_oww.rs:1682-1873`) [code].
- Otherwise the wake path runs, unless `suppressed` is true: hand mode alone, hands-free typing, or the meeting/TTS-mute
  state (`MeetingState::should_suppress_wake`, which includes "TTS playing") (`wakeword_oww.rs:1882-1891`) [code].
  **So while NEXUS speaks, the wake word model is not consulted at all**; only the barge-in listener runs.
- After TTS ends, the wake word stays deaf for `POST_TTS_MUTE_MS = 1000` ms (`wakeword_oww.rs:2647`, applied at
  `:2057-2062`) [code]. An open capture is not affected by this mute (the capture branch runs first) [code].

### 1.2 Wake → capture → endpoint

1. Wake word (openWakeWord, stage 1) → verifier (stage 2, cloud or smart mode) → `start_stt_capture_seeded` with audio
   after the wake point (`wakeword_oww.rs:3820-3822`) [code]. Wake cue sound plays after the wake is decided
   (AGENTS.md 2026-12-12) and its echo is excluded from VAD while audible (`wakeword_oww.rs:1710-1711`,
   `wake_cue.rs:29` 120 ms tail) [code]. Ctrl+Space opens a capture directly (`hotkey.rs`).
2. VAD per chunk: Silero probability when loaded (`silero_chunk_prob`), else an energy hysteresis that scales with the
   measured room noise floor (`endpoint_thresholds`, `wakeword_oww.rs:3879-3884`) [code].
3. End of turn: silence after confirmed speech of `STT_SILENCE_CHUNK_LIMIT = 5` chunks = **400 ms**, patient 10 = 800 ms
   after two mid-turn pauses; Ghost mode 3 = 240 ms / 6 = 480 ms (`wakeword_oww.rs:3302-3314`, `:1745-1756`,
   `:3888-3890`) [code]. Smart Turn (`smart_turn_poll`, `:3158`) may end the turn earlier or hold it longer
   [code]. Caps: 10 s max (`STT_MAX_CHUNKS = 125`, `:3435`), 8 s no-speech (`:3614`) [code].
4. The buffer is sent to STT on a new thread (`transcribe_and_emit`, `:1867`): Groq Whisper Large v3 Turbo first,
   Moonshine local fallback (AGENTS.md STT section). This is **batch** STT: nothing is transcribed until the endpoint
   fires [code].

### 1.3 Reply → speech

- Orchestrator → deterministic parser / NLU / 9Router / Worker. With `streamAnswers` (default off) the model's answer is
  streamed clause by clause into `tts::open_answer_stream` (`tts.rs:720-726`, `clause_stream.rs`) [code].
- Edge TTS streams audio as it arrives (`tts_edge_stream.rs`, on by default) [code]. Measured outside the app
  (change 202/203): first sound median ~1074–1319 ms streamed vs ~1339–1402 ms batch; with Edge streaming too,
  estimated 712 ms median / 932 ms p95 — **before** STT and the frontend hop are added [measured, change 202/203].
  In-app (change 205): first answer audio median 871 ms with both on vs 1476 ms off [measured, AGENTS.md 2026-11-26].
- Every playback path pushes the samples it hands to rodio into the AEC reference ring
  (`barge_gate::push_render_audio`, `tts.rs:1371`, `:1941`, `:1990`, `:2237`; `live_player.rs:137`) [code].
- After a line, the voice stays marked "speaking" for a tail: 500 ms normally, 200 ms after a question
  (`tts::tail_for`, `QUESTION_TAIL`, `tts.rs:733-777`) [code].

### 1.4 What happens when the owner talks over NEXUS (barge-in)

Live path (`bargeInNoWake` default **true**, `commands.rs:3723-3725`) [code], `wakeword_oww.rs:1987-2034`:

1. Each chunk is run through AEC3 (if a render reference is active) and then Silero.
2. **Onset** = Silero ≥ 0.5 (`vad::START_PROB`) and raw chunk RMS ≥ 0.005 (`BARGE_ONSET_RMS`, `:2651`) for **2
   consecutive chunks = 160 ms** [code]. If AEC or Silero is not available, the fallback is `EchoGate::update`, an
   energy ratio against the playback level: 10-chunk (800 ms) learn-only warm-up, then 3 chunks (240 ms) above
   `max(0.03, 3 × learned echo gain × peak reference)` (`barge_gate.rs:10-37`, `:232-280`) [code].
3. On onset (rate-limited to one per 1.5 s): `[TURN] barge onset` log, `barge_stats::note_onset`, **duck** NEXUS's
   voice to 25 % (`tts::duck(true)`, `DUCK_GAIN 250/1000`, `tts.rs:33-45`), emit `barge:duck` (orb to listening,
   speech not stopped, `orbRuntime.ts:271`), and open a **barge capture** seeded with 480 ms before the onset
   (`start_stt_capture_barge`, `:3829-3844`) [code].
4. The barge capture endpoints like any capture, but its VAD runs on AEC-cleaned audio + Silero, else
   `EchoGate::is_voice_chunk` corrected for the duck gain (`wakeword_oww.rs:1712-1734`) [code].
5. After batch STT, `barge_classify::classify` decides (`wakeword_oww.rs:4982-5013`, `barge_classify.rs:99-157`) [code]:
   - **Resume** (echo overlap ≥ 0.6 with NEXUS's last 30 s of speech, fillers "uh/um/hmm", or free talk such as TV):
     un-duck, emit `barge:resume`, NEXUS keeps talking.
   - **StopOnly** ("stop", "wait", "hold on", "be quiet", "shut up", "enough", …): `request_barge_in("barge-stop")`
     and `tts:stop`.
   - **StopAndRoute** (short replies "ok/yes/no/cancel/thanks", anything the deterministic parser accepts, anything
     with the wake name, a continuation): `request_barge_in("barge")`, then the transcript is handled as a new turn.
6. `request_barge_in` (`orchestrator.rs:3585-3594`) stops TTS, cancels the request, clears the TTS flag and drops
   queued follow-ups; wake/hotkey barge paths also wait `BARGE_DAC_DRAIN_MS = 250` ms (`:3572`) [code].
7. **The word "Nexus" is not needed** for barge-in in this path [code]. The older v4 path
   (`bargeInNoWake=false`) needs ~0.5 s sustained speech and one exact-only verify (`:1955-1986`, `:5646-5667`) [code].
8. `[BARGE]` line: outcome (stop/route/resume/dropped), onset→decision ms, words heard so far via
   `speech_sync::heard_words` (`barge_stats.rs:58`) [code]. No live onset→decision numbers are recorded in the docs
   I found [inference from a search of `docs/`].

**Consequence:** a real "stop" only silences NEXUS after onset (160 ms) + the rest of the word + the 400 ms endpoint +
the Groq round trip, i.e. roughly 0.9–1.5 s; until then the voice is ducked to 25 %, not silent [inference from
the code path; not measured].

### 1.5 After the reply: follow-up / answering a question

- When TTS ends, the frontend may open a follow-up window (`openFollowUpWindow`, `frontend/src/net/followUp.ts:86-140`):
  two IPC reads in parallel (`follow_up_window_secs` default 6, `meeting_active`), then `triggerFollowupListen(false,
  ms)` → wake handler → `invoke("start_stt_capture")` (`orbRuntime.ts:39-73`) [code]. Since 2026-12-12 it is an
  explicit turn, not the hot-mic origin (AGENTS.md) [code].
- **The follow-up capture is unseeded**: `start_stt_capture_with_origin` → `start_stt_capture_inner(origin, None)`
  (`wakeword_oww.rs:3652-3654`) [code]. Any word spoken between the end of NEXUS's audio and the moment the capture
  opens (tail 200/500 ms + IPC + React) is **not in the buffer** and cannot be recovered, even though the ring buffer
  `VERIFY_RING` held it [code + inference]. Before the 2026-12-12 fix this gap was 675 ms (measured in the owner's log);
  after the fix it is not measured.
- Ghost mode re-listens in a hot-mic loop with the directed-speech gate (`directed.rs`) [code].

### 1.6 Gemini Live mode (`voiceMode = "live"`, default classic)

- One websocket call: post-AEC 16 kHz PCM in, 24 kHz audio out (`gemini_live.rs`, `live_player.rs`) [code].
- Server VAD on with defaults: `realtimeInputConfig.automaticActivityDetection.disabled = false`
  (`gemini_live.rs:153`) [code]; no sensitivity, padding or silence settings are sent [code].
- Server `interrupted: true` → `LiveEvent::Interrupted` → player `stop()` flushes the queue (`gemini_live.rs:292`,
  `live_player.rs:5`) [code]. Local cut-in: mic RMS ≥ 0.04 for ≥ 150 ms while she speaks (`live_player.rs:14-16`)
  [code]. Change 229 itself warns: if the echo canceller leaks, that rule will cut her off on her own voice.
- Measured once (change 228/229, 2026-12-04): first audio 0.50 s on `gemini-4-live`; not yet heard in the app.

### 1.7 Echo cancellation in NEXUS: what it is and its weak points

`barge_gate.rs` wraps WebRTC AEC3 (`sonora`) with noise suppression, 10 ms frames at 16 kHz [code]. Points found while
reading the code (all **[inference]**, none measured):

1. **AEC restarts from zero every reply.** `reset_aec()` replaces the whole `AecProcessor` (`barge_gate.rs:121-125`)
   and is called on every unmuted chunk (`wakeword_oww.rs:2044`). AEC3 needs time to estimate the echo path and
   converge; the unit test only measures attenuation after 1.5 s of convergence (frames ≥ 150,
   `barge_gate.rs:496`). Meanwhile the AEC onset needs only 160 ms of Silero ≥ 0.5 and RMS ≥ 0.005 — and unlike
   `EchoGate`, the AEC path has **no warm-up**. Early in a reply, residual echo can look like speech → false duck
   (25 %) until the barge capture is classified Resume. Keeping one long-lived AEC instance across replies (reset
   only on device change) would keep the learned echo path.
2. **Long one-shot replies can misalign the reference.** `play_audio` pushes the whole utterance at `sink.append`
   (`tts.rs:1371`); the ring is capped at 8 s and drops the **oldest** samples (`barge_gate.rs:104`, `:158-160`). A
   non-streamed reply longer than 8 s loses its first seconds from the reference, so the ring head is seconds ahead
   of what the speaker plays — beyond any echo-path delay AEC3 can track. Streamed paths push piece by piece and are
   less exposed.
3. **The reference is consumed by mic time, not playback time.** One render frame is popped per mic frame only when
   `aec_process_chunk` runs; output-device latency is left to AEC3's delay estimator. When the ring empties between
   sentences, `active=false` and the barge path silently falls back to `EchoGate` (`barge_gate.rs:196-198`) [code].
4. Only the barge path and Gemini Live use AEC; the wake model never sees cleaned audio (it is simply muted during TTS)
   [code].

### 1.8 Where the time goes (one chat turn)

| Stage | Today | Evidence |
|---|---|---|
| End of speech → endpoint | 400 ms (800 ms patient; 240 ms Ghost); Smart Turn may change it | [code] |
| STT (Groq batch) | ~250–500 ms round trip | [inference, Groq figure in AGENTS.md ~247 ms + upload] |
| Router first token / whole answer | 480–648 ms median (Groq), p95 up to 1.6 s | [measured, change 202] |
| TTS first audio (Edge, streamed) | ~189 ms median per piece once connected; Edge synth 285–2632 ms per piece | [measured, 203/202] |
| End-of-speech → first sound, in app | 871 ms median (stream on) / 1476 ms (off) | [measured, change 205 in AGENTS.md] |
| Tail before "done" | 500 ms / 200 ms after a question | [code] |
| Follow-up mic open after a question | 675 ms before 2026-12-12 fix; now unmeasured | [measured / unmeasured] |
| Wake deaf after reply | 1000 ms | [code] |
| "Stop" over NEXUS → silence | ~0.9–1.5 s (ducked to 25 % meanwhile) | [inference] |

---

## Part 2. How Gemini Live and ChatGPT voice do it

### 2.1 Full duplex: the mic never stops, echo cancellation makes it safe

- Both products stream microphone audio continuously to a server while the model speaks; the server-side VAD watches
  that stream for the user starting to talk. Gemini: "By default, the model runs VAD on the continuous audio stream"
  [source: https://aistudio.google.com/docs/live-api/capabilities]. OpenAI: with VAD enabled the server "detects user
  speech, cancels the ongoing response, and starts a new one"
  [source: https://developers.openai.com/api/docs/guides/realtime-conversations].
- What keeps the model's own voice out of that stream is **acoustic echo cancellation at the client**: browsers
  (WebRTC `echoCancellation`, AEC3), phones (hardware/OS voice-processing I/O) and conferencing stacks. The OpenAI
  WebRTC path inherits the browser/OS AEC; the WebSocket path leaves capture and playback (and hence AEC) to the
  client [source: https://developers.openai.com/api/docs/guides/realtime-conversations; the AEC point is inference
  from how WebRTC capture works].
- WebRTC AEC3 needs the render (playback) signal and estimates the render→capture delay itself; capture is not
  processed until render data has arrived [source: https://webrtc.googlesource.com/src.git/+/HEAD/modules/audio_processing/aec3/block_processor.cc ,
  https://webrtc.googlesource.com/src/+/0275baa4a1/modules/audio_processing/aec3/render_delay_controller.cc].
- On Windows 11 the OS offers its own AEC on communications capture streams and lets an app choose the loopback
  reference endpoint (`IAcousticEchoCancellationControl::SetEchoCancellationRenderEndpoint`, build 22621+)
  [source: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iacousticechocancellationcontrol-setechocancellationrenderendpoint].
  That AEC uses the real device loopback, so it is aligned to what the speaker actually played [inference].

### 2.2 Deciding "user started" and "user is done"

OpenAI Realtime `turn_detection` [source: https://developers.openai.com/api/reference/resources/realtime/client-events ,
https://developers.openai.com/api/docs/guides/realtime-vad]:

| Field | Default | Meaning |
|---|---|---|
| `server_vad.threshold` | 0.5 | activation level 0–1 |
| `prefix_padding_ms` | 300 | audio kept from before the detected start |
| `silence_duration_ms` | 500 | silence that ends the turn |
| `create_response` | true | reply automatically at end of turn |
| `interrupt_response` | true | user speech interrupts the model |
| `idle_timeout_ms` | none (5000–30000) | optional |
| `semantic_vad.eagerness` | auto = medium | classifier on the user's words decides if they are finished; max wait low 8 s / medium 4 s / high 2 s |

Gemini Live `automaticActivityDetection` [source: https://aistudio.google.com/api-reference/live ,
https://aistudio.google.com/docs/live-api/capabilities]:

- `startOfSpeechSensitivity` (default HIGH), `endOfSpeechSensitivity` (default HIGH), `prefixPaddingMs` ("A value of
  0 may cause the beginning of words to be clipped"), `silenceDurationMs` (guide recommends 500–800 ms).
- `activityHandling`: `START_OF_ACTIVITY_INTERRUPTS` (default, barge-in) or `NO_INTERRUPTION`.
- Manual mode: client sends `activityStart` / `activityEnd`.

Key idea: **start** of speech is a fast acoustic decision (VAD, tens to a few hundred ms); **end** of speech is a
slower decision that semantic models stretch when the sentence sounds unfinished.

### 2.3 Interruption: cancel, clear, truncate

- Gemini: on a detected interruption the server "cancels and discards the ongoing generation", only content already
  sent stays in history, pending function calls are cancelled (IDs sent), and `serverContent.interrupted = true`; the
  client must "stop playing audio and clear any queued playback" [source: https://aistudio.google.com/docs/live-api/capabilities].
  Interrupted turns do not get `generationComplete` [source: https://aistudio.google.com/api-reference/live].
- OpenAI WebSocket: on `input_audio_buffer.speech_started` the client must "immediately stop playback of the model's
  audio and discard any queued audio", then send `conversation.item.truncate` with `audio_end_ms` = how much was
  played, so the conversation only holds what the user heard. Do not wait for `response.done` (status `cancelled`)
  before stopping. WebRTC/SIP: the server truncates unplayed audio itself; `output_audio_buffer.clear` clears it
  explicitly [source: https://developers.openai.com/api/docs/guides/realtime-conversations].
- Note the order: **stop sound first, at speech start**, classify later. The playback stops on VAD onset, not after
  transcription.

### 2.4 Native speech-to-speech vs cascade; latency

- GPT-4o responds to audio "in as little as 232 milliseconds, with an average of 320 milliseconds"; the old cascaded
  Voice Mode averaged 2.8 s (GPT-3.5) and 5.4 s (GPT-4) [source: https://openai.com/index/hello-gpt-4o/]. The gain
  came from one end-to-end model instead of three (vendor claim, not independently verified).
- Gemini Live native-audio models output audio directly (24 kHz), input 16-bit PCM at 16 kHz
  [source: https://aistudio.google.com/docs/live-api/capabilities].
- Transport: persistent WebSocket or WebRTC; audio streamed in small chunks (OpenAI examples use ~200 ms slices at
  24 kHz) [source: https://developers.openai.com/api/docs/guides/realtime-conversations]. The connection stays open
  for the whole session (session resumption on Gemini) [source: https://aistudio.google.com/api-reference/live].

### 2.5 Backchannels and false interruptions

- LiveKit adaptive interruption: after VAD fires, an acoustic model decides whether to yield; "uh-huh", "okay",
  "right", incidental sounds and background noise are filtered; in an STT pipeline only the backchannel part of the
  transcript is dropped; a 1 s cooldown at the start and end of agent speech
  [source: https://docs.livekit.io/agents/logic/turns/adaptive-interruption-handling/].
- LiveKit false interruption: by default "the agent resumes speaking from where it left off after a false
  interruption"; example timeout 2.0 s; `min_duration` / `min_words` gates before an interruption counts
  [source: https://docs.livekit.io/agents/build/turns/].
- Pipecat Smart Turn: audio-only end-of-turn model on the last 8 s, < 100 ms on CPU, recommended Silero `stop_secs`
  0.2 s with Smart Turn's own fallback `stop_secs` 3.0 s, 23 languages
  [source: https://docs.pipecat.ai/server/utilities/smart-turn/smart-turn-overview]. Pipecat `MinWords` interruption
  strategy, Kyutai Unmute cascade with semantic VAD (~450 ms target): sources listed in plan 195.

### 2.6 What the open-source cascades copy

Pattern used by Pipecat / LiveKit / Unmute: (1) mic always streaming, client AEC; (2) Silero VAD for fast onset,
short VAD stop (~200 ms) + a turn model for "is the sentence finished"; (3) **streaming** STT so words exist while the
user talks; (4) on onset over the agent: pause or stop audio immediately, then decide with words/acoustic model,
resume if false; (5) LLM tokens streamed to a streaming TTS; (6) truncate the assistant message to what was played.
[source: pages above; synthesis is inference].

---

## Part 3. Gap analysis and recommendations

### 3.1 Table

| Behaviour | Gemini / ChatGPT | NEXUS today | Gap | Fix in NEXUS terms |
|---|---|---|---|---|
| Mic open while speaking | Always, AEC'd | Always open; wake muted, barge listener only [code] | Small | — |
| Echo cancellation | Browser/OS/hardware AEC, aligned to real playback | AEC3 on barge path only; reset every reply; 8 s reference cap; ring timed by mic, not playback [code/inference] | Medium | See R2 |
| Start-of-speech over the voice | VAD onset → audio stops at once | Onset in 160 ms → duck to 25 %; stops only after endpoint + batch STT + classify [code] | **Large** (~1 s of talking over you) | R3 |
| End of turn | 500 ms server VAD or semantic VAD | 400 ms silence (800 ms patient) + Smart Turn [code] | Similar | Measure Smart Turn first (R6) |
| Words said right after a reply | Captured (stream never stops) | Follow-up capture starts after tail + IPC and is unseeded → first word can be lost [code] | **Large** (repeated commands) | R1 |
| Wake after a reply | n/a (no wake) | Deaf 1000 ms [code] | Medium | R1 removes need |
| Truncate to heard words | `conversation.item.truncate` / server truncation | `heard_words` only counted for the log; conversation keeps full reply [code; plan 195 C4] | Medium | R5 |
| False interruption (cough, TV) | Acoustic model + resume from cut | `Resume` un-ducks; TV free talk → Resume; but audio was ducked meanwhile [code] | Small-medium | R3 makes it quieter |
| Backchannel "mm-hmm" | Ignored, keeps talking | Filler list → Resume, but duck + capture + STT round trip happen first [code] | Small | R3 |
| Streaming STT | Yes (words while you talk) | Batch Groq; streaming only for captions (`stt_stream.rs`) [code] | Large for latency | R4 |
| Answer streamed to voice | Native | `streamAnswers` off by default; Edge streaming on [code] | Medium | R6 (turn on after measuring) |
| Model | Native speech-to-speech | Cascade; Gemini Live opt-in [code] | Structural | Accept; keep Live opt-in |

### 3.2 Recommended changes, ranked (value for the owner first, then risk)

**R1. Never lose the first word after a reply (highest value, low risk).** Seed the follow-up capture from
`VERIFY_RING`, starting at the moment TTS audio actually ended (e.g. `speech_sync` finish position or the
`tts_playing` falling edge timestamp), the same way `start_stt_capture_barge` seeds 480 ms
(`wakeword_oww.rs:3829-3844`). Better still: when a reply that asks a question ends, open the capture **from Rust**
at the TTS end instead of waiting for the frontend's two IPC calls and wake handler (`followUp.ts:86-133`,
`orbRuntime.ts:39-73`); the frontend only shows the orb. Keep the AEC-cleaned audio for the seed while the tail rings.
Risk: the seed contains NEXUS's last syllable → `directed::evaluate` already drops verbatim replays; `stt.rs` echo
filter exists. Measure: `[LAT]` "tts end → capture open" and count of follow-ups whose transcript starts mid-word.
*Addresses "no repeated commands" directly.* [inference]

**R2. Make AEC trustworthy before relying on it more (high value, low–medium risk).** In `barge_gate.rs`:
(a) do not recreate `AecProcessor` on every reset — clear the ring, keep the converged filter; (b) push the reference
in playback-sized pieces (or as rodio actually pulls samples) rather than whole utterances, and stop dropping the
oldest samples at 8 s (grow or refuse instead); (c) add a short AEC warm-up/confidence gate (e.g. ERLE estimate or the
first ~500 ms of each reply require a higher Silero score) in the onset at `wakeword_oww.rs:1998-2006`;
(d) log ERLE per reply. Alternative/companion on Windows 11: open the capture stream in communications mode with OS
AEC and `SetEchoCancellationRenderEndpoint` to the speaker NEXUS plays on — aligned by the OS, no extra RAM; only
where the endpoint supports it (`E_NOINTERFACE` otherwise). Gate: plan 195 C2 target (≤ 1 false self-cut / 30 min at
70 % volume on laptop speakers). [inference]

**R3. Stop the sound at onset, decide afterwards (high value, medium risk).** Today onset only ducks to 25 % and the
voice keeps going until STT + classify. Change the onset action to **pause** playback (rodio `Sink::pause`, keep the
queue and the `speech_sync` cursor) and start the barge capture; then: Resume → `sink.play()` from the same sample (a
true "continue where it left off", like LiveKit); StopOnly/StopAndRoute → `request_barge_in`. Add a resume timeout
(~1.5–2 s without meaningful words → resume) and use the streaming partial (R4) to decide sooner on the first 1–2
words. Risk: echo/TV false onsets now cause audible pauses instead of quieter speech, so ship **after R2** and keep the
duck as the fallback when AEC is inactive (`aec_process_chunk` → `None`). Files: `wakeword_oww.rs:2025-2031`,
`tts.rs` playback loops (`apply_duck`), `barge_classify.rs`, `orbRuntime.ts:271-300`. [inference]

**R4. Use streaming STT partials for turn decisions (high value for speed, medium risk/cost).** `stt_stream.rs`
already streams the same samples for captions (Deepgram key or local Moonshine `/stream`, `wakeword_oww.rs:1687`). Feed
its partials to (a) the barge classifier (decide stop/backchannel on the first words instead of after batch STT),
(b) early intent for short commands ("open notepad") so the batch Groq result only confirms. Keep Groq batch as the
final text (accuracy). Risk: second STT stream cost/RAM; local server ~250 MB model (AGENTS.md captions entry).
[inference]

**R5. Remember only what was heard (medium value, low risk).** On StopOnly/StopAndRoute, cut the assistant message in
`conversation.rs` to `speech_sync::heard_words()` (already computed for `[BARGE]`, `barge_stats.rs:58`) — NEXUS's
equivalent of `conversation.item.truncate`. Plan 195 C4. [code + inference]

**R6. Measure, then flip defaults (medium value, low risk).** Run the plan-195 C0 duplex replay and the in-app `[LAT]`
/ `[BARGE]` lines to get: onset→silence, false self-cuts, missed stops, follow-up first-word loss, Smart Turn early/late
ends. Then decide `streamAnswers` default on, Smart Turn policy, and whether `POST_TTS_MUTE_MS` (1000 ms) can shrink
once R2's AEC covers the tail. Nothing here is measured live yet for barge-in.

**R7 (later). Conversation mode** (plan 195 C5): after R1–R3, a session where every turn re-listens with the seeded,
Rust-opened capture, exits on silence / "that's all" / Esc / meeting.

### 3.3 Honest limits

- **Without good AEC, true full duplex on laptop speakers is not safe.** Gemini/ChatGPT run on devices whose AEC is
  tuned for their own hardware (phones) or the browser's AEC3 with an aligned reference. NEXUS's AEC3 is software-only,
  aligned by its own ring, and unmeasured on the owner's Intel SST mic; headphones remove the problem entirely
  [inference].
- **A cascade cannot reach ~320 ms average.** Endpoint (≥ 200–400 ms) + STT + LLM first token + TTS first audio adds up;
  the best open cascades aim at ~450–900 ms (Unmute target ~450 ms; plan 195 target ≤ 900 ms median). Native
  speech-to-speech (Gemini Live mode) is the only route to sub-500 ms, with the trade-offs already recorded in plan 195
  and change 229 (free-tier previews, commands bridged through tools) [source + inference].
- **Barge-in will always need a decision step** in a command assistant: stopping on every sound is wrong (TV), and
  "Resume" needs the words. The fix is to make the decision silent (pause) and fast (partials), not to remove it.
- Measured vs inferred: latency numbers in §1.8 marked measured come from change records 202/203/205/228; all barge
  timings, the AEC convergence/misalignment issues and the first-word loss are inferred from code and need a live log
  to confirm.

## Sources

- OpenAI Realtime VAD guide: https://developers.openai.com/api/docs/guides/realtime-vad
- OpenAI Realtime client events (defaults): https://developers.openai.com/api/reference/resources/realtime/client-events
- OpenAI Realtime conversations (interruptions, truncate, audio): https://developers.openai.com/api/docs/guides/realtime-conversations
- OpenAI GPT-4o announcement (latency): https://openai.com/index/hello-gpt-4o/
- Gemini Live capabilities: https://aistudio.google.com/docs/live-api/capabilities
- Gemini Live API reference: https://aistudio.google.com/api-reference/live
- LiveKit adaptive interruption: https://docs.livekit.io/agents/logic/turns/adaptive-interruption-handling/
- LiveKit turns: https://docs.livekit.io/agents/build/turns/
- Pipecat Smart Turn: https://docs.pipecat.ai/server/utilities/smart-turn/smart-turn-overview
- WebRTC AEC3 block processor / render delay controller: https://webrtc.googlesource.com/src.git/+/HEAD/modules/audio_processing/aec3/block_processor.cc ,
  https://webrtc.googlesource.com/src/+/0275baa4a1/modules/audio_processing/aec3/render_delay_controller.cc
- Windows AEC reference endpoint: https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iacousticechocancellationcontrol-setechocancellationrenderendpoint
- Further sources (Unmute, Full-Duplex-Bench, Pipecat strategies, AEC crates): see plan 195 "Sources".
