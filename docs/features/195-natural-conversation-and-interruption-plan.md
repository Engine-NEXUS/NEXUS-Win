# 195. Natural conversation and interruption (Gemini Live / ChatGPT voice style) — plan

Date: 2026-11-25. Status: **C0 (counters + log summary) and C1 (streamed answers, setting `streamAnswers`, default
off) built in source, tests pass, nothing run live** — see `docs/changes/202-duplex-c0-barge-counters-c1-streamed-answers.md`.
Follow-up built: Edge voice plays as its audio arrives (change 203, setting `edgeAudioStream`, off); with both
settings the live estimate is 712 ms median first sound (C1 target 900 ms, before speech-to-text and the frontend hop).
C2–C6 not started.

## 1. Goal

Talk to NEXUS like a person: no wake word between turns, it answers fast, you can cut in at any word and it stops at
once, understands *why* you cut in (stop / correction / new question / "mm-hmm"), remembers only what it actually said
before you cut in, and carries on. Background talk, TV and its own voice must not cut it off.

Constraints kept from earlier owner decisions: Windows first, free and BYOK (Groq / Gemini / Cerebras keys), local RAM
ceiling 600–700 MB, Edge TTS online / Kokoro offline, Voice Lock (owner only), commands keep running through the
deterministic parser and the command center.

## 2. How the reference products do it

| Product / project | Architecture | What we take |
|---|---|---|
| Gemini Live, ChatGPT Advanced Voice | One speech-to-speech model, full duplex, server-side VAD + echo handling, truncates the reply to what was played | The behaviour targets; "truncate to heard words" |
| OpenAI Realtime API | `conversation.item.truncate` with the played audio length after an interruption | Same idea, done locally with our caption word timings |
| Kyutai Unmute (open source) | Cascade: streaming STT with semantic VAD → any text LLM → TTS that accepts streamed text; ~450 ms target | Our architecture: cascade, stream every stage |
| Moshi, FLM-Audio, Freeze-Omni (open weights) | Native full-duplex speech models | Not for the laptop (GPU/RAM far over budget); only a future server option |
| Pipecat | Smart Turn v3 as end-of-turn stop strategy; `MinWords` interruption strategy | Smart Turn (already vendored); min-words / semantic gate before a real interruption |
| LiveKit Agents | Adaptive interruption model after VAD; false interruption → resume after 2 s silence | "Resume after false interruption" behaviour |
| WebRTC AEC3 (Rust ports `aec3`, `sonora-aec3`), speexdsp (`aec-rs`) | Acoustic echo cancellation with the playback signal as reference | Real AEC instead of our energy-ratio gate |
| Full-Duplex-Bench v1/v2 | Measures pause handling, backchannel, turn-taking, interruption | Our evaluation categories |

Decision: **cascade, streamed end to end** (Unmute pattern). A native speech-to-speech model would break the local
command path, the RAM budget and the free tier. Gemini Live can be an **opt-in chat-only backend** later (§5 phase C6);
its free-tier models are previews and one source says two of them shut down on 2026-11-17, so it must never be the
only path.

## 3. Where NEXUS stands today (from the code)

Legend: ✅ good enough · 🟡 exists, needs work · ❌ missing.

| # | Capability | Status | Where | What is missing |
|---|---|---|---|---|
| 1 | Barge-in choke point (stop TTS, cancel request, drain DAC) | ✅ | `orchestrator::request_barge_in`, change 69 | — |
| 2 | Barge-in without wake word | 🟡 | `barge_gate.rs` (energy ratio vs playback level, 240 ms onset) | Fooled by loud speakers / music; no real echo cancellation |
| 3 | Classify the interruption (resume / stop / stop-and-route) | 🟡 | `barge_classify.rs` | Keyword rules only; no "correction" vs "new question"; resume restarts instead of continuing |
| 4 | Echo cancellation | ❌ | — | Needs AEC with playback reference (biggest blocker for laptop speakers) |
| 5 | End-of-turn detection | 🟡 | `turn_detect.rs` (Smart Turn v3.2, wired, `turnEagerness`), `turn_complete.rs`, `turn_continue.rs` | No real-speech evaluation numbers; header still says "not wired" |
| 6 | Neural VAD | 🟡 | `vad.rs` Silero (default **off**) | Measure and decide default |
| 7 | Streaming STT partials | 🟡 | `stt_stream.rs` (Deepgram / local `/stream`) | Used only for captions; not used for early interruption decisions or early intent |
| 8 | LLM answer streamed into TTS | ❌ | `router.rs` / Worker return whole answers | Biggest latency gap (~2.5 s to first sound, change 131 `[LAT]`) |
| 9 | Streamed TTS by clause | ✅ | `tts.rs` streaming from 60 chars, persistent Edge connection | — (feed it tokens once #8 exists) |
| 10 | Knowing what was heard before the cut | 🟡 | `speech_sync.rs` playback cursor, caption word timings | Conversation memory stores the full reply, not the heard part |
| 11 | Continuous conversation (no wake word between turns) | 🟡 | follow-up window only after a question (`replyNeedsInput.ts`); Ghost hot mic | No "conversation mode" session with its own exit rules |
| 12 | Directed-speech gate (ignore TV / side talk) | ✅ | `directed.rs` | Re-check under conversation mode |
| 13 | Owner-only voice | ✅ | Voice Lock, `voice_profile.rs`, `speaker_embed.rs` | Per-turn cost during fast back-and-forth |
| 14 | Instant acknowledgements / fillers | ✅ | stock acks, cached phrases | Should not fire when the answer is already streaming |
| 15 | User backchannel ("mm-hmm", "right") does not stop NEXUS | 🟡 | `barge_classify` Resume for fillers | No pause-free continue; currently a stop + resume |
| 16 | Prosody / emotion | 🟡 | TTS emotion heuristic | Edge voice limited; low priority |
| 17 | Latency measurement | ✅ | `latency.rs` `[LAT]` line | Add barge-to-silence and false-cut counters |
| 18 | Conversation memory across turns | ✅ | `conversation.rs`, `memcore` | — |
| 19 | Evaluation set for duplex behaviour | ❌ | — | Needs owner recordings (own voice only) + TTS echo + TV clips |

Summary: interruption plumbing and memory are solid; the things that make it *feel* like Gemini Live — streamed
answers, real echo cancellation, understanding the interruption, a conversation session — are the work.

## 4. Targets (measured, not guessed)

| Metric | Today | Target |
|---|---|---|
| End of user speech → first NEXUS sound (chat answer) | ~2.5 s (`[LAT]`, change 131) | ≤ 900 ms median, ≤ 1.5 s p95 |
| User starts talking → NEXUS silent | ~240 ms onset + 250 ms drain | ≤ 300 ms |
| False cuts from NEXUS's own voice (laptop speakers, 70 % volume) | unmeasured | ≤ 1 per 30 min of speech |
| False cuts from TV / side talk | unmeasured | ≤ 1 per 30 min |
| Missed real interruptions | unmeasured | ≤ 5 % |
| Wrong "turn over" during a mid-sentence pause | unmeasured | ≤ 5 % |
| RAM added | — | ≤ 60 MB |

## 5. Phases

Each phase lands behind a setting (default off until its gate passes), with unit tests, a mutation check and an
owner live check.

**C0 — Measure first (no behaviour change).** Add `[BARGE]` counters (onset, classified as, resumed, false cut),
barge-to-silence time and heard-word count to the `[LAT]` line. Build `scripts/duplex_eval/` replay: owner clips
(own voice only) mixed over recorded NEXUS playback and TV audio, categories from Full-Duplex-Bench (pause,
backchannel, interruption, turn-taking). Gate: baseline report in `docs/testing/runs/`.

**C1 — Stream the answer into speech (largest win).** `router.rs` streaming for Groq / Cerebras / Gemini
(OpenAI-compatible SSE), Worker streaming response for the fallback; a token → clause buffer feeding
`tts::speak_streaming`; first clause spoken as soon as it ends; acks suppressed once tokens flow; cancellation
stops the HTTP stream as well as audio. Commands are untouched (they never reach the LLM). Gate: median first sound
≤ 900 ms on 50 chat questions.

**C2 — Real echo cancellation.** Feed the exact samples handed to rodio as the render reference into AEC3 (`aec3`
crate, BSD-style licence check first; `aec-rs`/speexdsp as fallback), run the mic capture through it before the
wake engine, barge gate and STT. Keep `barge_gate` as a second gate on the cleaned signal. Must not change wake
recall (replay with `nexus wake replay`). Gate: false self-cuts ≤ 1 / 30 min at 70 % volume on the owner laptop.

**C3 — Understand the interruption.** While NEXUS speaks, use streaming partials: first 1–3 words decide. Classes:
`stop`, `backchannel` (keep talking, no pause), `correction` ("no, I meant…" → cancel and re-answer with the
correction), `new_request` (route), `noise` (resume). Rules first (`barge_classify` extended), Smart Turn + word
count as tie-breakers; LiveKit-style false-interruption resume: if nothing meaningful arrives within 1.5 s, continue
from the cut word, not from the start. Gate: eval set ≥ 95 % correct class, ≤ 5 % missed stops.

**C4 — Remember only what was heard.** On cut, use `speech_sync` cursor + caption word timings to truncate the
assistant turn to the heard words before it goes to `conversation.rs` and the next prompt ("You were saying… [cut
after 'the second option']"). Gate: unit tests + live check that "what were you saying?" continues from the right
place.

**C5 — Conversation mode.** "Let's talk" / Ctrl+Space hold → a session where every turn re-listens without the wake
word (re-uses the Ghost hot-mic loop pattern and `directed.rs`), Smart Turn decides turn end, ends on "that's all",
2 min silence, Esc, or a meeting. Orb shows a distinct "in conversation" state. Gate: 10-minute owner conversation
with no wake word, no self-cuts, no stuck orb.

**C6 — Optional speech-to-speech backend (later, opt-in).** Gemini Live as a chat-only backend inside conversation
mode for owners who want its voice; commands still go through NEXUS first; tool calls bridged to the command center;
falls back to the cascade on any error or quota. Only after C1–C5 pass.
*2026-12-03: brought forward by the owner and built as plan 212 Part B (change 229), still opt-in and off by default.*

Order: C0 → C1 → C2 → C3 → C4 → C5 → C6. C1 and C2 are independent and can run in parallel after C0.

## 6. Risks

- AEC on Windows: playback and capture clocks drift; Intel SST mic already unstable. Mitigation: delay estimation in
  AEC3, keep the energy gate, kill switch.
- Streaming LLM text can say something the full answer would have corrected; keep answers short in conversation mode.
- Conversation mode raises false-accept exposure: Voice Lock + directed gate stay on; never run file / power actions
  from conversation mode without the normal confirmation.
- Free-tier rate limits with many short turns (Groq 20 RPM STT): count turns per minute and fall back to local STT.

## 7. Decisions for the owner

1. C1 first (speed) or C2 first (talk over speakers)? Recommended: C1, it is the most visible.
2. Conversation mode entry phrase and hotkey.
3. Whether C6 (Gemini Live) is wanted at all.

## Sources

- Full-Duplex-Bench: https://arxiv.org/html/2503.04721v3 ; v2 (ACL 2026): https://aclanthology.org/2026.acl-short.4.pdf
- FLM-Audio: https://arxiv.org/html/2509.02521v2
- Kyutai Unmute: https://kyutai.org/2025/05/22/unmute.html , https://kyutai.org/blog/2025-07-03-tts-unmute-open-source
- LiveKit adaptive interruption: https://docs.livekit.io/agents/logic/turns/adaptive-interruption-handling/ , https://livekit.com/blog/adaptive-interruption-handling
- Pipecat interruptions / turn strategies: https://docs.pipecat.ai/server/utilities/interruption-strategies , https://docs.pipecat.ai/server/utilities/user-turn-strategies
- AEC crates: https://docs.rs/crate/aec3/0.4.0 , https://docs.rs/crate/sonora-aec3/0.1.0 , https://docs.rs/crate/aec-rs/=1
- Gemini Live pricing / free tier (secondary sources, verify): https://www.cekura.ai/blogs/gemini-live-api-pricing , https://firebase.google.com/docs/ai-logic/live-api
- NVIDIA NemotronLabs VoiceChat (single secondary source, unverified): https://rits.shanghai.nyu.edu/ai/nvidia-releases-nemotronlabs-voicechat-an-open-full-duplex-voice-model
