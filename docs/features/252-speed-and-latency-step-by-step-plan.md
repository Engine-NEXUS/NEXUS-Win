# 252 — Speed and latency: a step-by-step plan (2026-12-20)

Plan only. No code is changed by this document. Each step below is one pull request, done in order, measured before
and after, and behind a setting where it changes behaviour.

Built on: [jarvis-speed/01](../research/jarvis-speed/01-instant-voice-plan-2026-11-26.md) (phases 0-5),
[RAM and latency roadmap](../research/2026-11-30-ram-states-and-latency-roadmap.md) (Tier 1 done in
[change 222](../changes/222-latency-tier1-optimizations.md), Tier 2 open), [change 209](../changes/209-latency-quick-wins.md),
the 2026-12-15 stall fixes in `AGENTS.md`, and open PR 110 (uncalled wakes). Everything below was checked against
`main` at `7de809a`.

## 1. Where a turn spends its time today

Times from the end of the owner's speech. M = measured (sources above), C = code constant.

| Stage | Today | Source |
|---|---|---|
| Wake speech check (cloud, Groq) | median **0.47 s** per wake, timeout 1.2 s, a second try up to 0.7 s | M (one log), `wakeword_oww.rs` `VERIFY_TIMEOUT_MS`, `VERIFY_RETRY_MS` |
| End-of-speech wait | 400 ms silence (800 ms after two pauses); Smart Turn now on by default | C, `STT_SILENCE_CHUNK_LIMIT`, `read_smart_turn` |
| Speech to text (Groq Whisper turbo, whole clip) | 217-638 ms | M |
| Rule parser | 14-49 ms (one 440 ms) | M |
| Cloud answer (Cerebras, then Groq gpt-oss) | 448-1,120 ms; streamed answers built but **off** | M; `read_stream_answers` default false |
| First audio (Edge, warm) | 31-117 ms | M |
| **Cloud question, total** | **about 1.3-2.0 s** to the first word, plus the 0.47 s wake check before it | M |
| Ghost / WhatsApp steps | fixed sleeps: WhatsApp 3.8 s, app launch 2.5 s, browser up to 1.9 s | C, `live/commands/*.rs` |

Industry target for a voice agent that feels natural: about **1.1 s** mouth to ear, with STT about 350 ms, first
answer token about 375 ms and first audio about 100 ms ([Twilio, Nov 2025](https://www.twilio.com/en-us/blog/developers/best-practices/guide-core-latency-ai-voice-agents)).

**Targets for NEXUS** (unchanged from jarvis-speed/01): a local command makes its sound and starts within **0.6-0.8 s**;
a cloud answer speaks its first word within **1.0-1.2 s**; no rise in false wakes or wrong actions.

## 2. The biggest finding: the free quotas, not the code

Groq's own rate-limit page lists, for the free plan, **100 requests a day** for `whisper-large-v3-turbo` and
**100 requests a day** for `openai/gpt-oss-20b` and `-120b`, with 10 per minute
([Groq rate limits](https://console.groq.com/docs/rate-limits), read 2026-12-19). NEXUS already logged Groq's own
429 saying the key allows 100 speech requests a day (2026-12-15 entry in `AGENTS.md`).

Today one turn can spend **two or three** speech requests: the wake check (`stt::transcribe_samples_verbose`, plus a
second try on the full buffer), then the command. So the key runs out after roughly 35-50 turns. After that:
- speech falls to local Moonshine (slower, cold start up to about 2 s), and
- the wake check refuses or fires on sound alone, which is what PR 110 describes for 2026-12-17 and 2026-12-18.

Cerebras, first in the answer cascade, now offers only a 30-day, $5 trial on its free tier
([Cerebras rate limits](https://inference-docs.cerebras.ai/support/rate-limits)). If the owner's trial has ended,
**every** cloud answer first waits for a refusal from Cerebras. `router.rs` has no memory of a refusal: a 429 or 401
is retried on the next turn. STT already remembers Groq's refusal (`stt_cloud_limited_until`); the answer cascade does not.

So steps 1 and 2 come first: they remove whole round trips and stop the slowdown that starts mid-day.

## 3. The steps, in order

Each step: what changes, files, how it is measured, the test, and how to undo it.

### Step 1 — Stop spending cloud calls on the wake (finish the wake series)
- **Change:** merge PR 110, then its two stacked follow-ups ("a slow check keeps the command", "on-device wake check").
  The on-device check replaces the Groq wake check with the local engine (kept warm), so a wake costs no quota and
  no network round trip.
- **Files:** `wakeword_oww.rs`, `wake_check.rs`, `lazy_stt.rs`, `stt.rs`.
- **Measure:** `[WAKE]` lines over one day: wake-to-listening p50 / p95, false wakes per hour, Groq requests per wake.
- **Success:** wake-to-listening p95 ≤ 300 ms for confident wakes; zero Groq requests spent on wakes; false wakes per
  hour no higher than before.
- **Undo:** each PR in the series keeps the old check behind its own setting.

### Step 2 — Remember refusals in the answer cascade
- **Change:** a small per-provider record, like STT's `stt_cloud_limited_until`: on 429 read `retry-after` (and Groq's
  `x-ratelimit-reset-requests`), on 401/402/403 mark the key unusable until it changes; skip that provider until then.
  Read `x-ratelimit-remaining-requests` from every Groq reply and log it, so the Command Hub can show what is left today.
- **Files:** `router.rs` (attempt list, `call_openai_compatible`), `commands.rs` (persist like `stt_cloud_limited_until`).
- **Measure:** `[LAT]` answer stage before and after, on turns where a provider is refusing.
- **Success:** no turn waits for a provider that refused in the last reset window; answer p50 unchanged when all work.
- **Tests:** unit tests on the skip rule (429 with and without `retry-after`, 401, key changed, reset passed).
- **Undo:** setting `cascadeRemembersRefusals` (default on), off restores today's order.

### Step 3 — One speech request per turn, never two
- **Change:** after step 1, audit every other caller of the Groq STT chain on a normal turn (barge captures already
  go local when over 2.5 s). Live captions already run the local stream: when the local final text is confident and
  the turn is a short command, use it and skip the Groq upload (roadmap 2C).
- **Files:** `stt.rs`, `stt_stream.rs`, `wakeword_oww.rs` (`transcribe_and_emit`).
- **Measure:** Groq requests per turn (target 1.0 or less) and STT stage time.
- **Success:** the daily key lasts the owner's whole day; STT accuracy on the held-out commands does not drop.
- **Undo:** setting off, Groq always transcribes.

### Step 4 — Speak answers as they are written (turn on streamed answers)
- **Change:** the code is built (`streamAnswers`, change 202) and measured 1,174 → 712 ms median to first sound. It
  is off only because its live gate was never run. Run the gate (20 spoken questions, the owner's voice), then make it
  the default if it passes. Also stop the stock ack ("Working on it") once answer text is arriving (open since 209).
- **Files:** `commands.rs` (default), `router.rs` (`stream_raw`), `tts_edge_stream.rs`, `frontend/src/net/ackDefer.ts`.
- **Measure:** `[LAT]` first-audio p50 / p95 on the same 20 questions, streamed on and off.
- **Success:** first word p50 ≤ 1.2 s, p95 ≤ 1.8 s; no cut-off or repeated clauses.
- **Undo:** `"streamAnswers": false`.

### Step 5 — Start a safe command while the owner is still speaking
- **Change:** `actWhileSpeaking` (P5, change 252) is built and off. Test it on the held-out command set: a steady
  `open <app>` starts from live partials; the final transcript must agree. Never for send, delete, merge, shut down.
- **Files:** `early_turn.rs`, `orchestrator.rs`.
- **Measure:** `[LAT-ACT]` total for open/focus/play commands, on and off.
- **Success:** command start p50 ≤ 0.6 s from end of speech; zero actions the final transcript did not confirm.
- **Undo:** `"actWhileSpeaking": false`.

### Step 6 — Replace fixed sleeps with "wait until ready"
- **Change:** one helper `wait_until(max, poll 25 ms, check)` and use it for the blind sleeps in
  `live/commands/whatsapp.rs` (2,000 + 3 × 500 + 300 ms), `launcher.rs` (600 + 400 + 1,500 ms) and `browser.rs`
  (up to 1,900 ms). Each check is the window or element the next step needs; the old sleep stays as the maximum.
- **Measure:** time per Ghost / WhatsApp workflow, ten runs each, before and after.
- **Success:** 1-3 s less per workflow with no new failures; the maximum wait never grows.
- **Undo:** the maximum equals today's sleep, so a failed check behaves as today.

### Step 7 — Keep the audio output open
- **Change:** one persistent output stream worker (as `wake_cue.rs` does) instead of `OutputStream::try_default()` at
  each line in `tts.rs` (three places) and `live_player.rs`; close after idle, reopen on a device change (roadmap 2A).
- **Measure:** first-audio stage on cached lines.
- **Success:** 30-120 ms off every spoken line; headset switch still works.
- **Undo:** setting off, a stream per line as today.

### Step 8 — Understand more commands without the cloud
- **Change:** run the local classifier when online too, before a parser miss goes to cloud chat (jarvis-speed phase 2).
  A wrong or chat turn costs the owner a repeat, which is the longest delay of all.
- **Files:** `orchestrator.rs` (online path), `nlu_client.rs`, `intent_parser.rs`.
- **Measure:** held-out owner commands: right action, wrong action, sent to chat.
- **Success:** right action ≥ 85 %, wrong action ≤ 2 %.
- **Undo:** classifier back to offline only.

### Step 9 — Faster start-up (last)
- **Change:** profile `[BOOT-TIMING]` and load the wake model and app registry in parallel ahead of the stage window
  (roadmap 2F).
- **Success:** first wake possible sooner after sign-in; measured on three cold boots.

## 4. What only the owner can decide or provide

- **Quotas.** Steps 1-3 make the free Groq key last; a paid Groq plan (Developer tier) or a paid Cerebras key would
  remove the limit. That spends money, so it is the owner's choice and is not part of any step.
- **Live runs.** Every step's success line needs a live run on the laptop in the owner's voice. CI proves the code, not
  the speed.
- **Order.** Steps can be reordered; steps 1 and 2 are first because they fix the mid-day slowdown.

## 5. Not recommended now

- A cloud speech-to-speech model: measured 0.6-1.2 s to first audio elsewhere, sends all speech to the cloud
  (jarvis-speed/01 §1). Revisit only if step 4 misses its target.
- Switching STT to a streaming cloud service (for example Deepgram Flux, which has its own end-of-turn model):
  paid, and steps 1-3 should first show whether Groq plus the local stream is enough.
