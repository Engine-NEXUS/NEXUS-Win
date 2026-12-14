# 242: Voice duplex, follow-up listening and barge-in — plan and status (2026-12-14)

Research: `docs/research/voice-duplex/01-how-gemini-chatgpt-listen-and-talk-vs-nexus-2026-12-14.md` (read it first; this
plan does not repeat it). Builds on plan 195 (natural conversation and interruption) and plan 212 (Gemini Live).
Change records: 244 to 248 (one per fix).

## 1. Why this work exists

The owner asked how Gemini and ChatGPT voice stop talking when the user speaks, keep the mic open and answer with no
delay, and what NEXUS must change to get closer. The research found NEXUS's mic is always physically open, and that the
real gaps are in what happens around a reply, not in whether the mic is open:

| # | Gap in NEXUS (code, 2026-12-14) | What the products do | Fix |
|---|---|---|---|
| 1 | The answer capture to a question opens 200 to 700 ms after the voice ends and starts with no audio: the first words are lost, so an answer is repeated. | Mic never stops; the user's audio is continuous. | R1 (changes 244) |
| 2 | The echo canceller was rebuilt on every idle 80 ms chunk, dropped the start of replies over 8 s, and had no warm-up. | AEC is always on and converged. | R2 (245) |
| 3 | Talking over NEXUS only turned its voice down to 25 %; it stopped after endpoint + batch STT + classify (about 0.9 to 1.5 s, estimated). | Playback stops the instant speech starts; the decision comes after (OpenAI `speech_started`, Gemini `interrupted`). | R3 (248) |
| 4 | The streaming recogniser was used for captions only and was off while NEXUS speaks. | Server VAD + streaming decisions on the first words. | R4 (247) |
| 5 | A cut-off reply stayed whole in memory, so the model "remembered" words the owner never heard. | `conversation.item.truncate` keeps only what was heard. | R5 (246) |

Not in scope here (research R6, R7): measuring first (plan 195 C0 duplex replay), flipping defaults (`streamAnswers`,
Smart Turn policy, the 1000 ms post-reply wake mute), the Windows 11 OS echo cancellation, a conversation mode.

## 2. Design, fix by fix

### R1 — follow-up capture keeps the first words (two halves)
- Half 1 (`start_stt_capture_after_reply`): a follow-up capture is seeded from the mic ring with the audio since NEXUS's voice
  ended (`MeetingState::ms_since_tts_ended`). Pure `followup_seed_samples`: nothing if NEXUS never spoke or the voice ended more
  than 2 s ago; never older than the previous capture's start; never more than the ring holds. The screen opts in with
  `seedFromReplyEnd` (every non-hot-mic follow-up); the Ghost hot-mic loop is never seeded.
- Half 2 (`preopen_follow_up`): after a line that asks something ends (voice + tail), Rust opens the capture itself. Conditions
  are a pure function (`preopen_allowed`). A claim-or-abort handshake keeps it safe: the screen's own follow-up start adopts the live
  capture (`claim_preopened`), otherwise Rust closes it after 1500 ms so the mic never listens without the screen knowing.
- Settings: `followUpRustOpen` (hidden, default on).

### R2 — echo canceller that can be trusted
- `reset()` keeps the converged AEC3 filter (rebuilt only after 120 s idle); reference cap 60 s with newest-refused (the start stays
  aligned); the AEC-based onset is ignored for the first 40 frames (400 ms) of a reply; a per-reply `[AEC] … erle X dB` log line.

### R5 — remember only what was heard
- `speech_sync::heard_text` is the words that had started playing; `barge_stats::note_onset` keeps it; on a stop or stop-and-route
  outcome `conversation::cut_last_response_to_heard` cuts the newest turn's response after the last heard word and appends
  ` ...[cut off]`. Unchanged when nothing, or everything, was heard, when the heard words are not the start of that response, or when the
  newest turn is older than 5 minutes.

### R4 — stop from the first words (streaming)
- A barge capture may stream while NEXUS speaks (warm local server, or `localSttOnly`, or the owner's Deepgram key with captions on;
  never Groq progressive requests, never in a meeting or Ghost). `barge_classify::early_stop` accepts only an unmistakable stop
  ("stop", "wait", "hold on", "be quiet", "that's enough") in at most 6 words. `barge_early_partial` then stops the voice once per
  capture; the final `StopOnly` path finds nothing left to stop. Settings: `bargeEarlyStop` (hidden, default on).

### R3 — pause instead of duck
- `tts::pause_for_barge` pauses the rodio sink in `apply_duck` (called every tick by every playback loop); `duck(false)` (resume, stop,
  a new reply) or a 12 s limit ends it. Only an onset that came through the echo canceller pauses (`onset_pauses`); the energy-ratio
  fallback keeps the 25 % duck. While paused the AEC far end is silence and the reference is not consumed (`set_render_paused`).
  Settings: `bargePause` (hidden, default on).

## 3. Pull requests (stacked)

1. **PR 1 — listening side** (`feat/voice-followup-and-echo`): research + plan; R1 half 1; R1 half 2; R2.
2. **PR 2 — barge-in side** (`feat/voice-barge-in`, based on PR 1): R5; R4; R3; docs, live-test checklist and status.

Each commit carries its own change record, tests and (where it adds a setting) the off switch.

## 4. Verification done (offline only)

- Unit tests per fix (see each change record) and `cargo test --lib` for the touched modules; frontend type-check.
- Nothing was run in the app: NEXUS was not started, no audio was heard, no latency measured. Every number in the research
  that is not in a change record is an estimate.

## 5. What the owner should check live (after a rebuild; protocol in `docs/testing/voice-duplex-live-checklist.md`)

1. Ask something NEXUS answers with a question; answer at once. Log: `stt-capture: follow-up seeded with Nms` or
   `claimed (opened by Rust …)`; the first word must be in the transcript. Count repeats before and after.
2. Read `[AEC] reply:` lines: erle near 0 dB means the canceller cancels nothing; then set `bargePause` to false.
3. Talk over a long reply: it must stop sounding at once (pause) and either continue from the same word (echo, filler) or end.
4. Say "stop" over a reply with the local speech server warm: log `barge early stop from the partial`.
5. After a cut-off reply ask "what did you say about X": the thread holds only the heard part (`...[cut off]`).

## 6. Rollback

Each behaviour has a hidden off switch in `settings.json`: `followUpRustOpen`, `bargeEarlyStop`, `bargePause` (all `false` restores
the previous behaviour for that part). R1 half 1, R2 and R5 have no switch; they are small and revert cleanly with their commit.

## 7. Open items

- Measure first (plan 195 C0): onset to silence, false self-cuts, missed stops, follow-up first-word loss.
- A resume timeout shorter than 12 s for a paused voice (for example 1.5 to 2 s with no meaningful words).
- Using the streaming partial for early intent of short commands, not only for stop words.
- Windows 11 OS echo cancellation (`SetEchoCancellationRenderEndpoint`) as an alternative or companion to AEC3.
- The reference of the canceller is timed by the mic, not by playback.

## 8. Status (2026-12-14, end of the day)

| Fix | Change record | PR | State |
|---|---|---|---|
| R1 first half: seed the follow-up capture | 244 | 1 | built, unit tested, not run live |
| R1 second half: Rust opens the answer capture | 244 | 1 | built, unit tested, not run live |
| R2: echo canceller keeps its filter and reference | 245 | 1 | built, unit tested, not run live |
| R5: remember only what was heard | 246 | 2 | built, unit tested, not run live |
| R4: stop from the first words (streaming) | 247 | 2 | built, unit tested, not run live; needs a warm local speech server |
| R3: pause instead of duck | 248 | 2 | built, unit tested, not run live; ship only if `[AEC]` ERLE is healthy |

Each commit was built and tested in a clean checkout of the base commit. Live protocol: `docs/testing/voice-duplex-live-checklist.md`.
Not started: R6 (measure, then flip defaults), R7 (conversation mode).
